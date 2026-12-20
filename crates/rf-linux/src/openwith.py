"""Desktop associations and launching, using the same GIO registry as GNOME."""
import json
import os
import sys
from gi.repository import Gio

def content_type(path):
    file = Gio.File.new_for_path(path)
    try:
        info = file.query_info("standard::content-type", Gio.FileQueryInfoFlags.NONE, None)
        mime = info.get_content_type()
        if mime:
            return mime
    except Exception:
        pass
    # Archive members can have a name but no extracted file yet.
    return Gio.content_type_guess(os.path.basename(path), None)[0] or "application/octet-stream"

def handlers(paths):
    result = {}
    common = None
    for mime in dict.fromkeys(content_type(path) for path in paths):
        available = {}
        default = Gio.AppInfo.get_default_for_type(mime, False)
        candidates = ([default] if default else []) + list(Gio.AppInfo.get_all_for_type(mime) or [])
        for app in candidates:
            desktop_id = app.get_id()
            if not desktop_id or desktop_id == "com.rustyfiles.linux.desktop":
                continue
            if not app.supports_files() and not app.supports_uris():
                continue
            available[desktop_id] = app.get_display_name() or app.get_name() or desktop_id
        if common is None:
            result = available
            common = set(available)
        else:
            common.intersection_update(available)
        if not common:
            break
    return [(key, name) for key, name in result.items() if key in common]

paths = json.load(sys.stdin)
if sys.argv[1] == "list":
    print(json.dumps(handlers(paths)))
else:
    app = Gio.DesktopAppInfo.new(sys.argv[2])
    if not app:
        raise SystemExit("Application no longer registered")
    if not app.launch([Gio.File.new_for_path(p) for p in paths], None):
        raise SystemExit("Application launch failed")
