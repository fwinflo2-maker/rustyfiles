"""XDG FileChooser backend using RustyFiles' native picker and a private socket."""
import json
import mimetypes
import os
from pathlib import Path
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
from gi.repository import Gio, GLib

launcher, fallback, state = sys.argv[1:4]

def registration():
    try:
        return json.loads(Path(state).read_text())
    except (OSError, ValueError):
        return {}

def current_launcher():
    return registration().get("launcher", launcher)

def current_fallback():
    return registration().get("fallback_bus", fallback)

NAME = "org.freedesktop.impl.portal.desktop.rustyfiles"
FRONT = "org.freedesktop.portal.Desktop"
OBJ = "/org/freedesktop/portal/desktop"
IFACE = "org.freedesktop.impl.portal.FileChooser"
REQ = "org.freedesktop.impl.portal.Request"
XML = "<node><interface name='" + IFACE + "'>" + "".join(
    "<method name='" + m + "'><arg type='o' direction='in'/><arg type='s' direction='in'/>"
    "<arg type='s' direction='in'/><arg type='s' direction='in'/><arg type='a{sv}' direction='in'/>"
    "<arg type='u' direction='out'/><arg type='a{sv}' direction='out'/></method>"
    for m in ("OpenFile", "SaveFile", "SaveFiles")) + "</interface></node>"
REQUEST_XML = "<node><interface name='" + REQ + "'><method name='Close'/></interface></node>"
info = Gio.DBusNodeInfo.new_for_xml(XML)
req_info = Gio.DBusNodeInfo.new_for_xml(REQUEST_XML)
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
loop = GLib.MainLoop()
requests = {}

def report(message):
    print("[RustyFiles FileChooser] " + message, file=sys.stderr, flush=True)


def authorized(sender):
    try:
        return sender == bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus",
            "org.freedesktop.DBus", "GetNameOwner", GLib.Variant("(s)", (FRONT,)),
            GLib.VariantType.new("(s)"), Gio.DBusCallFlags.NONE, 2000, None).unpack()[0]
    except GLib.Error:
        return False

def array_path(data):
    if not data: return None
    try:
        value = os.fsdecode(bytes(data).rstrip(b"\0"))
        return value if os.path.isabs(value) and "\0" not in value else None
    except (ValueError, TypeError):
        return None

def simple_globs(rule):
    # The picker matches * and ?, case-insensitively. Normalize common GTK
    # case classes such as *.[jJ][pP][gG] and expand small positive classes.
    if ";" in rule or "\\" in rule:
        return None
    out = [""]
    i = 0
    while i < len(rule):
        ch = rule[i]
        if ch == "[":
            end = rule.find("]", i + 1)
            if end < 0:
                return None
            group = rule[i + 1:end]
            if not group or any(c in group for c in "!^-[]*?;"):
                return None
            options = list(dict.fromkeys(c.lower() for c in group))
            if len(out) * len(options) > 256:
                return None
            out = [prefix + c for prefix in out for c in options]
            i = end + 1
        elif ch == "]":
            return None
        else:
            out = [prefix + ch for prefix in out]
            i += 1
    return out

def mime_globs(mime):
    if mime == "*/*":
        return ["*"]
    prefix = mime[:-1] if mime.endswith("/*") else None
    if prefix:
        mimetypes.init()
        out = ["*" + ext for ext, kind in mimetypes.types_map.items() if kind.startswith(prefix)]
    else:
        out = ["*" + ext for ext in mimetypes.guess_all_extensions(mime)]
    # Python's extension table omits many formats known to GNOME. The system
    # MIME database supplies additional suffixes, including multi-part ones.
    try:
        with open("/usr/share/mime/globs2", encoding="utf-8") as source:
            for line in source:
                fields = line.rstrip("\n").split(":", 3)
                if len(fields) < 3:
                    continue
                _, kind, glob = fields[:3]
                if (kind.startswith(prefix) if prefix else kind == mime):
                    converted = simple_globs(glob)
                    if converted:
                        out.extend(converted)
    except OSError:
        pass
    return list(dict.fromkeys(out))

def patterns(rules, saving=False):
    pats = []
    for kind, rule in rules:
        converted = simple_globs(rule) if kind == 0 else mime_globs(rule) if kind == 1 else None
        if not converted:
            if saving:
                # A SaveFile filter is a UI hint. Do not send the user to
                # GNOME just because the format has no local glob mapping.
                # Keep the real filter ID in the D-Bus response.
                report("Filtro de gravação sem conversão exacta; a mostrar todos os ficheiros")
                return "*"
            raise ValueError("Filter requires native backend")
        pats.extend(converted)
    return "*" if "*" in pats else ";".join(dict.fromkeys(pats)) or "*"

def build_choices(raw):
    choices = []
    seen = set()
    for ident, label, options, selected in raw or []:
        if ident in seen:
            raise ValueError("Duplicate choice")
        seen.add(ident)
        options = list(options)
        allowed = [key for key, _ in options] if options else ["false", "true"]
        if selected not in allowed:
            selected = allowed[0]
        choices.append(dict(id=ident, label=label, options=options, selected=selected))
    return choices

def selected_choices(request, result):
    provided = dict(result.get("choices", []))
    values = []
    for choice in request["choices"]:
        allowed = [key for key, _ in choice["options"]] if choice["options"] else ["false", "true"]
        value = provided.get(choice["id"])
        if value not in allowed:
            raise ValueError("Invalid choice result")
        values.append((choice["id"], value))
    return values

def save_names(raw):
    names = []
    for item in raw or []:
        name = os.fsdecode(bytes(item).rstrip(b"\0"))
        if not name or name in (".", "..") or "/" in name or "\0" in name:
            raise ValueError("Invalid SaveFiles name")
        names.append(name)
    if not names:
        raise ValueError("Empty SaveFiles request")
    return names

def unique_targets(folder, names):
    # Do not create or overwrite files. Only propose distinct locations;
    # the caller and the desktop portal retain responsibility for writing.
    used = set()
    targets = []
    for name in names:
        stem, ext = os.path.splitext(name)
        candidate = Path(folder) / name
        number = 1
        while str(candidate) in used or os.path.lexists(candidate):
            candidate = Path(folder) / f"{stem} ({number}){ext}"
            number += 1
            if number > 10000:
                raise ValueError("Too many conflicting file names")
        used.add(str(candidate))
        targets.append(str(candidate))
    return targets

def build_request(member, app, title, opts):
    if opts.get("directory") and opts.get("multiple") and member == "OpenFile":
        raise ValueError("Multiple folders require native backend")
    saving = member in ("SaveFile", "SaveFiles")
    mode = "Save" if member == "SaveFile" else "Folder" if member == "SaveFiles" or opts.get("directory") else "Open"
    filters = list(opts.get("filters") or [])
    current = opts.get("current_filter")
    if current and current not in filters:
        filters.append(current)
    idx = filters.index(current) + 1 if current in filters else 1
    folder = array_path(opts.get("current_folder"))
    file = array_path(opts.get("current_file"))
    name = opts.get("current_name") or ""
    if file:
        folder, basename = os.path.split(file)
        name = name or basename
    folder_from_app = bool(folder)
    if saving and (not folder or not os.path.isdir(folder)):
        # A save dialog without a concrete starting directory must not open
        # on RustyFiles' virtual Home page, where no filename can be resolved.
        folder = str(Path.home())
        folder_from_app = False
    return dict(mode=mode, multi=bool(opts.get("multiple") and mode == "Open"),
        title=title, ok_label=opts.get("accept_label", "").replace("_", ""), folder=folder,
        file_name=name, filters=[dict(name=x, spec=patterns(r, saving)) for x,r in filters],
        filter_index=idx, default_ext="", overwrite_prompt=(mode == "Save"), owner=0,
        app=app, folder_label="", folder_from_app=folder_from_app,
        choices=build_choices(opts.get("choices")),
        save_files=save_names(opts.get("files")) if member == "SaveFiles" else []), filters

class Request:
    def __init__(self, params, invocation, member):
        self.params, self.invocation, self.member = params, invocation, member
        self.handle, self.app, self.parent, self.title, self.options = params.unpack()
        self.cancel = threading.Event()
        self.native = False
        self.reg = bus.register_object(self.handle, req_info.interfaces[0], self.close, None, None)
    def close(self, conn, sender, path, iface, method, params, inv):
        if not authorized(sender):
            inv.return_dbus_error("org.freedesktop.DBus.Error.AccessDenied","Not the portal")
            return
        self.cancel.set()
        if self.native:
            bus.call(current_fallback(), self.handle, REQ, "Close", None, None, Gio.DBusCallFlags.NONE, 3000, None, None, None)
        inv.return_value(GLib.Variant("()", ()))
        self.done(1, {})
    def done(self, code, results):
        if requests.pop(self.handle, None) is self:
            self.invocation.return_value(GLib.Variant("(ua{sv})", (code, results)))
            bus.unregister_object(self.reg)
        return False
    def native_dialog(self):
        if self.cancel.is_set() or self.handle not in requests:
            return False
        self.native = True
        report("Encaminhamento para o backend anterior: " + self.member)
        def completed(conn, res, *args):
            try:
                response = conn.call_finish(res)
                if requests.pop(self.handle, None) is self:
                    self.invocation.return_value(response)
                    bus.unregister_object(self.reg)
            except GLib.Error:
                self.done(2,{})
        bus.call(current_fallback(), OBJ, IFACE, self.member, self.params,
            GLib.VariantType.new("(ua{sv})"), Gio.DBusCallFlags.NONE, 2147483647, None, completed, None)
        return False
    def run(self):
        try:
            request, filters = build_request(self.member, self.app, self.title, self.options)
            report(f"fix21: {self.member} -> {request['mode']}; {len(filters)} filtro(s), {len(request['choices'])} opção(ões)")
            result = self.pick(request)
            if self.cancel.is_set(): return
            if result.get("windows"):
                GLib.idle_add(self.native_dialog)
                return
            if not result.get("ok"):
                GLib.idle_add(self.done,1,{})
                return
            paths = result.get("paths", [])
            if not paths or not all(isinstance(p,str) and os.path.isabs(p) for p in paths):
                raise ValueError("Invalid selection")
            if not request["multi"] and len(paths) != 1:
                raise ValueError("Unexpected multiple selection")
            if request["mode"] == "Folder" and not all(os.path.isdir(p) for p in paths):
                raise ValueError("Not a directory")
            if request["mode"] == "Open" and not all(os.path.isfile(p) for p in paths):
                raise ValueError("Not a file")
            if self.member == "SaveFiles":
                paths = unique_targets(paths[0], request["save_files"])
            if request["mode"] == "Save" and (os.path.isdir(paths[0]) or not Path(paths[0]).parent.is_dir()):
                raise ValueError("Invalid save destination")
            results = {"uris": GLib.Variant("as", [Path(p).as_uri() for p in paths])}
            if request["choices"]:
                results["choices"] = GLib.Variant("a(ss)", selected_choices(request, result))
            if request["mode"] == "Open":
                results["writable"] = GLib.Variant("b", all(os.access(p, os.W_OK) for p in paths))
            ix = int(result.get("filter_index", 1))-1
            if 0 <= ix < len(filters):
                results["current_filter"] = GLib.Variant("(sa(us))", filters[ix])
            GLib.idle_add(self.done,0,results)
        except Exception as exc:
            report(type(exc).__name__ + ": " + str(exc))
            if not self.cancel.is_set():
                GLib.idle_add(self.native_dialog)

    def pick(self, request):
        runtime = os.environ.get("XDG_RUNTIME_DIR")
        launcher = current_launcher()
        if not runtime or not Path(launcher).is_file() or os.stat(runtime).st_uid != os.getuid() or os.stat(runtime).st_mode & 0o077:
            raise RuntimeError("No persistent launcher or runtime directory")
        with tempfile.TemporaryDirectory(prefix="rustyfiles-pick-",dir=runtime) as tmp:
            sockpath = os.path.join(tmp,"pick.sock")
            private_cfg = Path(tmp)/"config"
            private_cfg.mkdir(mode=0o700)
            config = Path(GLib.get_user_config_dir())/"rustyfiles"/"settings.toml"
            if config.is_file():
                shutil.copyfile(config, private_cfg/"settings.toml")
            env = os.environ.copy()
            for key in ("APPIMAGE","APPDIR","OWD","RUSTYFILES_LAUNCH_PATH","RUSTYFILES_INSTANCE","LD_LIBRARY_PATH"):
                env.pop(key,None)
            env.update(RUSTYFILES_MULTI_INSTANCE="1", RUSTYFILES_CONFIG_DIR=str(private_cfg), RUSTYFILES_TRACE_START="1")
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as server:
                server.bind(sockpath)
                os.chmod(sockpath,0o600)
                server.listen(1)
                server.settimeout(.25)
                child = subprocess.Popen([launcher,"--pick",sockpath],env=env,start_new_session=True)
                try:
                    deadline=time.monotonic()+45
                    while not self.cancel.is_set():
                        if child.poll() is not None or time.monotonic()>deadline:
                            raise RuntimeError("RustyFiles picker did not connect")
                        try: conn,_=server.accept(); break
                        except socket.timeout: continue
                    else: raise RuntimeError("Cancelled")
                    with conn:
                        report("fix21: picker conectado")
                        ready_deadline = time.monotonic() + 35
                        ready = Path(tmp) / "ready"
                        conn.settimeout(.25)
                        body=json.dumps({k:v for k,v in request.items() if k != "save_files"}).encode()
                        conn.sendall(struct.pack("<I",len(body))+body)
                        def read(n):
                            data=bytearray()
                            while len(data)<n:
                                if self.cancel.is_set(): raise RuntimeError("Cancelled")
                                try: part=conn.recv(n-len(data))
                                except socket.timeout:
                                    if child.poll() is not None: raise EOFError("Picker exited")
                                    if not ready.is_file() and time.monotonic() > ready_deadline:
                                        raise TimeoutError("Picker connected but did not create a window")
                                    continue
                                if not part: raise EOFError("Picker closed")
                                data.extend(part)
                            return data
                        size=struct.unpack("<I",read(4))[0]
                        if size>16*1024*1024: raise ValueError("Response too large")
                        return json.loads(read(size))
                finally:
                    try: child.wait(timeout=2 if not self.cancel.is_set() else 0)
                    except subprocess.TimeoutExpired:
                        try: os.killpg(child.pid,signal.SIGTERM)
                        except ProcessLookupError: pass
                        try: child.wait(timeout=3)
                        except subprocess.TimeoutExpired:
                            try: os.killpg(child.pid,signal.SIGKILL)
                            except ProcessLookupError: pass
                            child.wait()

def method(conn, sender, path, iface, member, args, invocation):
    if not authorized(sender):
        invocation.return_dbus_error("org.freedesktop.DBus.Error.AccessDenied","Not the portal")
        return
    handle = args.get_child_value(0).get_string()
    if handle in requests:
        invocation.return_dbus_error("org.freedesktop.DBus.Error.Failed","Duplicate request")
        return
    report("Pedido recebido: " + member)
    req=Request(args,invocation,member)
    requests[handle]=req
    if not Path(state).is_file():
        req.native_dialog()
    else:
        threading.Thread(target=req.run,daemon=True).start()

def revision():
    try:
        st = Path(__file__).stat()
        return (st.st_ino, st.st_mtime_ns, st.st_size)
    except OSError:
        return None

loaded_revision = revision()
def reload_if_idle():
    if not requests and revision() != loaded_revision:
        report("Backend actualizado; será reactivado pelo D-Bus.")
        loop.quit()
        return False
    return True

GLib.timeout_add_seconds(3, reload_if_idle)
reg=bus.register_object(OBJ,info.interfaces[0],method,None,None)
report("fix21: Backend registado na sessão")
owner=Gio.bus_own_name_on_connection(bus,NAME,Gio.BusNameOwnerFlags.NONE,None,lambda *_:loop.quit())
loop.run()
Gio.bus_unown_name(owner)
