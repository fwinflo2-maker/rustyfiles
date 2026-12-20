"""Opt-in FileChooser registration; only modifies the user's portal preference."""
import json
import os
import re
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path
from gi.repository import Gio, GLib

KEY = "org.freedesktop.impl.portal.FileChooser"
BUS = "org.freedesktop.impl.portal.desktop.rustyfiles"
CFG = Path(GLib.get_user_config_dir())
DATA = Path(GLib.get_user_data_dir())
BASE = CFG / "rustyfiles"
STATE = BASE / "portal-registration.json"
SERVICE = DATA / "dbus-1/services" / (BUS + ".service")
DESC = Path("/usr/share/xdg-desktop-portal/portals/rustyfiles.portal")
FLAGS = GLib.KeyFileFlags.KEEP_COMMENTS | GLib.KeyFileFlags.KEEP_TRANSLATIONS
DESCRIPTOR = b"[portal]\nDBusName=org.freedesktop.impl.portal.desktop.rustyfiles\nInterfaces=org.freedesktop.impl.portal.FileChooser;\nUseIn=zorin;GNOME;\n"

def ensure_descriptor(allow_admin):
    if DESC.is_file():
        info = keyfile(DESC)
        if (info.get_string("portal", "DBusName") != BUS
                or KEY not in info.get_string_list("portal", "Interfaces")):
            raise RuntimeError("Já existe um descritor com este nome que não pertence ao RustyFiles.")
        return
    if not allow_admin:
        raise RuntimeError("Descritor do portal ausente. Volta a activar o selector nas Definições.")
    if not DESC.parent.is_dir():
        raise RuntimeError("O XDG Desktop Portal não está instalado. Instala a versão DEB através da Loja de Software.")
    if not Path("/usr/bin/pkexec").is_file():
        raise RuntimeError("A autorização gráfica Polkit não está disponível. Instala a versão DEB através da Loja de Software.")
    # On Zorin's portal version, implementation descriptors live in the
    # system portal directory. Request authorization via the desktop agent.
    # Fixed executable, destination and bytes: no shell, no user-supplied
    # privileged path or root access to the rest of the application.
    result = subprocess.run(["/usr/bin/pkexec", "--disable-internal-agent",
        "/usr/bin/tee", str(DESC)], input=DESCRIPTOR, stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE, timeout=120)
    if result.returncode != 0:
        raise RuntimeError("Não foi autorizada a instalação do descritor do portal. Podes tentar novamente ou instalar o DEB pela Loja de Software.")
    if not DESC.is_file() or DESC.read_bytes() != DESCRIPTOR:
        raise RuntimeError("O descritor do portal não foi instalado correctamente.")


def atomic(path, content):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        f.write(content)
        tmp = Path(f.name)
    try:
        os.replace(tmp, path)
    finally:
        tmp.unlink(missing_ok=True)

def keyfile(path):
    key = GLib.KeyFile()
    if path and path.is_file():
        key.load_from_file(str(path), FLAGS)
    return key

def value(key, name, default=""):
    try:
        return key.get_string("preferred", name)
    except GLib.Error:
        return default

def portal_desktop():
    # The broker runs in the user service environment, not the AppImage's.
    try:
        pid = int(subprocess.check_output(["systemctl", "--user", "show",
            "xdg-desktop-portal.service", "-p", "MainPID", "--value"],
            text=True, timeout=2).strip())
        if pid:
            for item in Path(f"/proc/{pid}/environ").read_bytes().split(b"\0"):
                if item.startswith(b"XDG_CURRENT_DESKTOP="):
                    return os.fsdecode(item.split(b"=", 1)[1])
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    try:
        env = subprocess.check_output(["systemctl", "--user", "show-environment"], text=True, timeout=2)
        for item in env.splitlines():
            if item.startswith("XDG_CURRENT_DESKTOP="):
                return item.split("=", 1)[1]
    except (OSError, subprocess.SubprocessError):
        pass
    return os.environ.get("XDG_CURRENT_DESKTOP", "")

def names():
    return [x + "-portals.conf" for x in portal_desktop().lower().split(":")
            if re.fullmatch(r"[a-z0-9_-]+", x)] + ["portals.conf"]

def effective():
    dirs = [CFG, *map(Path, GLib.get_system_config_dirs()), Path("/etc"),
            DATA, *map(Path, GLib.get_system_data_dirs()), Path("/usr/share")]
    for directory in dict.fromkeys(dirs):
        for name in names():
            candidate = directory / "xdg-desktop-portal" / name
            if candidate.is_file():
                return candidate
    return None

def fallback(key):
    options = (value(key, KEY) or value(key, "default")).split(";") + ["gtk", "gnome"]
    for name in options:
        if not re.fullmatch(r"[a-zA-Z0-9_-]+", name) or name == "rustyfiles":
            continue
        path = DESC.with_name(name + ".portal")
        if not path.is_file():
            continue
        info = keyfile(path)
        if KEY in info.get_string_list("portal", "Interfaces"):
            return name, info.get_string("portal", "DBusName")
    raise RuntimeError("Não foi encontrado um backend FileChooser de recurso (GTK/GNOME).")

def status():
    try:
        path = effective()
        return DESC.is_file() and SERVICE.is_file() and path is not None and value(keyfile(path), KEY).split(";")[0] == "rustyfiles"
    except Exception:
        return False

def check_backend():
    conn = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    response = conn.call_sync(BUS, "/org/freedesktop/portal/desktop",
        "org.freedesktop.DBus.Introspectable", "Introspect", None,
        GLib.VariantType.new("(s)"), Gio.DBusCallFlags.NONE, 7000, None)
    if KEY not in response.unpack()[0]:
        raise RuntimeError("O serviço D-Bus não exporta a interface FileChooser.")

def enable(launcher, backend, interactive=True):
    ensure_descriptor(interactive)
    if not launcher.is_file() or not os.access(launcher, os.X_OK):
        raise RuntimeError("O executável permanente do RustyFiles não está disponível.")
    if any(c in str(launcher) + str(backend) for c in "\r\n"):
        raise RuntimeError("Caminho inválido para o serviço do portal.")
    if SERVICE.exists() and "# RustyFiles FileChooser" not in SERVICE.read_text():
        raise RuntimeError("Já existe um serviço personalizado com este nome.")
    source = effective()
    if source is None:
        raise RuntimeError("Não encontrei a configuração do portal desta sessão; não vou substituir os restantes backends.")
    user_dir = CFG / "xdg-desktop-portal"
    dest = source if source.parent == user_dir else user_dir / names()[0]
    key = keyfile(source)
    if STATE.exists():
        state = json.loads(STATE.read_text())
        if Path(state["path"]) != dest:
            raise RuntimeError("Desactiva a integração anterior antes de alterar a configuração de outro ambiente.")
    else:
        state = {"path": str(dest), "original": dest.read_text() if dest.exists() else None,
                 "prior": value(key, KEY), "had_key": value(key, KEY, None) is not None}
    # Use the previous selection when re-enabling.
    if value(key, KEY).split(";")[0] == "rustyfiles":
        if state["prior"]:
            key.set_string("preferred", KEY, state["prior"])
        else:
            key.remove_key("preferred", KEY)
    fb, fallback_bus = fallback(key)
    key.set_string("preferred", KEY, "rustyfiles;" + fb)
    text = key.to_data()[0]
    state["installed"] = text
    state["launcher"] = str(launcher)
    state["fallback_bus"] = fallback_bus
    # Record the original before creating the new preference.
    service = "# RustyFiles FileChooser\n[D-BUS Service]\nName=" + BUS + "\nExec=" + " ".join(
        shlex.quote(str(arg)) for arg in ("/usr/bin/python3", "-I", backend, launcher, fallback_bus, STATE)
    ) + "\n"
    old_service = SERVICE.read_bytes() if SERVICE.is_file() else None
    if old_service != service.encode():
        atomic(SERVICE, service.encode())
    try:
        if interactive or old_service != service.encode():
            check_backend()
    except Exception as exc:
        if old_service is None:
            SERVICE.unlink(missing_ok=True)
        else:
            atomic(SERVICE, old_service)
        raise RuntimeError("O backend RustyFiles não respondeu no D-Bus: " + str(exc)) from exc
    state_bytes = json.dumps(state).encode()
    if not STATE.is_file() or STATE.read_bytes() != state_bytes:
        atomic(STATE, state_bytes)
    if not dest.is_file() or dest.read_bytes() != text.encode():
        atomic(dest, text.encode())
    if not status():
        raise RuntimeError("A configuração do portal não foi confirmada.")

def follow(launcher, backend):
    # Startup refresh is opt-in only. Never prompt for root or take over
    # a FileChooser that the user (or another program) has selected.
    if STATE.is_file() and status():
        enable(launcher, backend, interactive=False)

def restart_portal():
    subprocess.run(["/usr/bin/systemctl", "--user", "restart", "xdg-desktop-portal.service"],
        check=True, timeout=30, capture_output=True)
    conn = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    response = conn.call_sync("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop",
        "org.freedesktop.DBus.Introspectable", "Introspect", None,
        GLib.VariantType.new("(s)"), Gio.DBusCallFlags.NONE, 7000, None)
    if "org.freedesktop.portal.FileChooser" not in response.unpack()[0]:
        raise RuntimeError("O portal reiniciou mas ainda não disponibiliza o FileChooser. Termina a sessão e volta a entrar.")

def disable():
    if STATE.is_file():
        state = json.loads(STATE.read_text())
        dest = Path(state["path"])
        if dest.is_file():
            current = dest.read_text()
            if current == state["installed"]:
                if state["original"] is None:
                    dest.unlink()
                else:
                    atomic(dest, state["original"].encode())
            else:
                key = keyfile(dest)
                if value(key, KEY).split(";")[0] == "rustyfiles":
                    if state["had_key"]:
                        key.set_string("preferred", KEY, state["prior"])
                    else:
                        key.remove_key("preferred", KEY)
                    atomic(dest, key.to_data()[0].encode())
        STATE.unlink()
    if SERVICE.is_file() and "# RustyFiles FileChooser" in SERVICE.read_text():
        SERVICE.unlink()

if __name__ == "__main__":
    command = sys.argv[1]
    if command == "status":
        sys.exit(0 if status() else 1)
    if command == "enable":
        enable(Path(sys.argv[2]), Path(sys.argv[3]))
    elif command == "follow":
        follow(Path(sys.argv[2]), Path(sys.argv[3]))
    elif command == "restart":
        restart_portal()
    elif command == "disable":
        disable()
    elif command == "diagnose":
        path = effective()
        print("Desktop do portal:", portal_desktop())
        print("Configuração efectiva:", path)
        print("FileChooser:", value(keyfile(path), KEY, "(não definido)"))
        print("Descritor:", DESC.is_file(), "Serviço:", SERVICE.is_file())
        if SERVICE.is_file():
            check_backend()
            print("Backend D-Bus: interface disponível")

