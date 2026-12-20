"""Per-user FileManager1 bridge; enabled only by the RustyFiles switch."""
import fcntl
import os
import subprocess
import sys
from pathlib import Path
from gi.repository import Gio, GLib

launcher, service = map(Path, sys.argv[1:3])
if not service.is_file() or not launcher.is_file():
    sys.exit(1)
# Only one bridge (including a queued owner) per user's session.
lock = open(str(service) + ".rustyfiles-lock", "a")
try:
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
except BlockingIOError:
    sys.exit(0)
name = "org.freedesktop.FileManager1"
obj = "/org/freedesktop/FileManager1"
xml = "<node><interface name='org.freedesktop.FileManager1'>" + "".join(
    f"<method name='{m}'><arg type='as' direction='in'/><arg type='s' direction='in'/></method>"
    for m in ("ShowFolders", "ShowItems", "ShowItemProperties")
) + "</interface></node>"
info = Gio.DBusNodeInfo.new_for_xml(xml)
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
loop = GLib.MainLoop()
children = []

def method(connection, sender, path, interface, member, params, invocation):
    if member == "ShowItemProperties":
        invocation.return_dbus_error("org.freedesktop.DBus.Error.NotSupported", "RustyFiles: propriedades remotas ainda não implementadas.")
        return
    try:
        uris, _ = params.unpack()
        paths = [Gio.File.new_for_uri(uri).get_path() for uri in uris]
        if not all(paths):
            raise ValueError("RustyFiles: apenas caminhos locais são suportados.")
        if member == "ShowFolders":
            for target in paths:
                children.append(subprocess.Popen([str(launcher), target], start_new_session=True))
        elif member == "ShowItems":
            for target in paths:
                children.append(subprocess.Popen([str(launcher), "--select", target], start_new_session=True))
        invocation.return_value(GLib.Variant("()", ()))
    except Exception as error:
        invocation.return_dbus_error("org.freedesktop.DBus.Error.Failed", str(error))

registration = bus.register_object(obj, info.interfaces[0], method, None, None)
# REPLACE_EXISTING when the current owner permits it; otherwise queue.
# Never terminate Nautilus or close the user's file manager windows.
bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "RequestName",
              GLib.Variant("(su)", (name, 2)), GLib.VariantType.new("(u)"), Gio.DBusCallFlags.NONE, -1, None)

def check():
    children[:] = [p for p in children if p.poll() is None]
    try:
        valid = service.is_file() and "# RustyFiles folder integration" in service.read_text() and launcher.is_file()
    except OSError:
        valid = False
    if not valid:
        loop.quit()
        return False
    return True

GLib.timeout_add_seconds(2, check)
try:
    loop.run()
finally:
    bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ReleaseName",
                  GLib.Variant("(s)", (name,)), GLib.VariantType.new("(u)"), Gio.DBusCallFlags.NONE, 2000, None)
    bus.unregister_object(registration)
