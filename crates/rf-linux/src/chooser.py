import sys
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gio
file = Gio.File.new_for_path(sys.argv[1])
dialog = Gtk.AppChooserDialog.new(None, Gtk.DialogFlags.MODAL, file)
widget = dialog.get_widget()
widget.set_show_default(True)
widget.set_show_recommended(True)
widget.set_show_fallback(True)
widget.set_show_other(True)
try:
    if dialog.run() == Gtk.ResponseType.OK:
        app = dialog.get_app_info()
        if app:
            app.launch([file], None)
finally:
    dialog.destroy()
