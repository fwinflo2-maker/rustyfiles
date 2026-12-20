import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import Shell from 'gi://Shell';
import St from 'gi://St';
import Meta from 'gi://Meta';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const xml = `<node><interface name="org.rustyfiles.Glass">
<method name="Apply"><arg type="u" direction="in"/><arg type="u" direction="in"/>
<arg type="b" direction="out"/></method>
<method name="Status"><arg type="s" direction="out"/></method></interface></node>`;

export default class RustyGlass extends Extension {
    enable() {
        this._layers = new Map();
        this._status = 'A aguardar pedido do RustyFiles';
        this._bus = Gio.DBusExportedObject.wrapJSObject(xml, this);
        this._bus.export(Gio.DBus.session, '/org/rustyfiles/Glass');
    }

    Status() {
        return `fix04 | camadas=${this._layers.size} | ${this._status}`;
    }

    Apply(pid, radius) {
        this._status = `Sem janela normal para pid=${pid}, raio=${radius}`;
        let executable = '';
        try {
            executable = GLib.file_read_link(`/proc/${pid}/exe`).split('/').pop();
        } catch (_) { /* The compositor may lack access to /proc. */ }
        let active = false;
        for (const actor of global.get_window_actors()) {
            const win = actor.meta_window;
            if (!win || win.get_pid() !== pid || win.get_window_type() !== Meta.WindowType.NORMAL)
                continue;
            const ids = [win.get_wm_class(), win.get_wm_class_instance(), win.get_gtk_application_id?.()];
            if (executable !== 'rustyfiles' &&
                !ids.some(id => ['com.rustyfiles.linux', 'rustyfiles'].includes(id?.toLowerCase()))) {
                this._status = `Identificador inesperado: ${ids.join(', ')} pid=${pid}`;
                continue;
            }
            if (!radius) {
                this._status = 'Desligado';
                this._remove(actor);
                continue;
            }
            try {
                let record = this._layers.get(actor);
                if (!record) {
                    const layer = new St.Widget({reactive: false, can_focus: false,
                        style: 'background-color: rgba(0,0,0,0.005);' });
                    const effect = new Shell.BlurEffect({mode: Shell.BlurMode.BACKGROUND,
                        brightness: 1.0});
                    const prop = 'radius' in effect ? 'radius' : 'sigma';
                    if (!(prop in effect)) throw new Error('Shell.BlurEffect sem radius ou sigma');
                    layer.add_effect(effect);
                    const resize = () => {
                        const frame = win.get_frame_rect();
                        const buffer = win.get_buffer_rect();
                        layer.set_position(frame.x - buffer.x, frame.y - buffer.y);
                        layer.set_size(frame.width, frame.height);
                    };
                    actor.insert_child_at_index(layer, 0);
                    record = {layer, effect, prop, signals: []};
                    this._layers.set(actor, record);
                    record.signals.push([actor, actor.connect('destroy', () => this._remove(actor, true))]);
                    record.signals.push([win, win.connect('size-changed', resize)]);
                    record.signals.push([actor, actor.connect('notify::width', resize)]);
                    resize();
                }
                const r = Math.min(radius, 80);
                const value = record.prop === 'radius' ? r : Math.ceil(r / 2);
                if (record.effect[record.prop] !== value) {
                    record.effect[record.prop] = value;
                    record.layer.queue_redraw();
                }
                this._status = `pid=${pid} ${record.prop}=${value} ${record.layer.width}x${record.layer.height}`;
                active = true;
            } catch (error) {
                this._status = String(error);
                this._remove(actor);
                console.error('RustyFiles Glass', error);
            }
        }
        return active;
    }

    _remove(actor, destroying = false) {
        const record = this._layers.get(actor);
        if (!record) return;
        this._layers.delete(actor);
        for (const [object, id] of record.signals) {
            if (!destroying || object !== actor)
                object.disconnect(id);
        }
        if (!destroying) record.layer.destroy();
    }

    disable() {
        this._bus.unexport();
        this._bus = null;
        for (const actor of [...this._layers.keys()]) this._remove(actor);
        this._layers = null;
    }
}
