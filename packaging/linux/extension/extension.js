// Wayland lets no program see the windows of others or the screen behind it.
// The desktop itself can, so this part of the island runs there. It answers
// over the user's own message bus, and draws nothing. Only the island gets
// pictures, and only of what is behind its own window.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Mtk from 'gi://Mtk';
import Shell from 'gi://Shell';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const NAME = 'io.github.coppsary.Skylight.Desktop';
const PATH = '/io/github/coppsary/Skylight/Desktop';
// Of each window, the front one last: its process, x, y, width, height,
// whether it fills the screen, and whether it has the keyboard.
const WINDOWS = 'a(uiiiibb)';
const FACE = `<node><interface name="${NAME}">
    <method name="Windows"><arg type="${WINDOWS}" direction="out"/></method>
    <method name="Raise"><arg type="au" direction="in"/><arg type="b" direction="out"/></method>
    <method name="Look">
        <arg type="i" direction="in"/><arg type="i" direction="in"/>
        <arg type="i" direction="in"/><arg type="i" direction="in"/>
        <arg type="ay" direction="out"/>
    </method>
    <signal name="Changed"><arg type="${WINDOWS}"/></signal>
</interface></node>`;
// Every so many pixels become one. The island blurs them anyway.
const LESS = 4;
// Moving a window changes it many times a second.
const PAUSE = 60;
const KINDS = [
    Meta.WindowType.NORMAL, Meta.WindowType.DIALOG, Meta.WindowType.MODAL_DIALOG, Meta.WindowType.UTILITY,
];

export default class Skylight extends Extension {
    enable() {
        this._told = '';
        this._wait = 0;
        this._ties = [];
        this._watched = new Map();
        this._asker = [];
        const soon = () => this._soon();
        const tie = (on, names) => names.forEach(n => this._ties.push([on, on.connect(n, soon)]));
        tie(global.display, ['notify::focus-window', 'restacked', 'in-fullscreen-changed']);
        tie(global.window_manager, ['switch-workspace', 'minimize', 'unminimize', 'map', 'destroy']);
        this._ties.push([global.display, global.display.connect('window-created', (_, w) => this._follow(w))]);
        global.get_window_actors().forEach(a => this._follow(a.meta_window));

        this._face = Gio.DBusExportedObject.wrapJSObject(FACE, this);
        this._face.export(Gio.DBus.session, PATH);
        this._name = Gio.DBus.session.own_name(NAME, Gio.BusNameOwnerFlags.NONE, null, null);
    }

    disable() {
        Gio.DBus.session.unown_name(this._name);
        this._face.unexport();
        this._face = null;
        this._ties.forEach(([on, id]) => on.disconnect(id));
        this._ties = [];
        this._watched.forEach((ids, w) => ids.forEach(id => w.disconnect(id)));
        this._watched.clear();
        if (this._wait)
            GLib.source_remove(this._wait);
        this._wait = 0;
    }

    _follow(window) {
        if (this._watched.has(window))
            return;
        const ids = ['position-changed', 'size-changed', 'workspace-changed']
            .map(n => window.connect(n, () => this._soon()));
        ids.push(window.connect('unmanaged', () => {
            this._watched.get(window)?.forEach(id => window.disconnect(id));
            this._watched.delete(window);
            this._soon();
        }));
        this._watched.set(window, ids);
    }

    // Says what changed, but not more often than anyone would notice.
    _soon() {
        if (this._wait)
            return;
        this._wait = GLib.timeout_add(GLib.PRIORITY_DEFAULT, PAUSE, () => {
            this._wait = 0;
            const all = this._list();
            const told = JSON.stringify(all);
            if (told !== this._told) {
                this._told = told;
                this._face.emit_signal('Changed', new GLib.Variant(`(${WINDOWS})`, [all]));
            }
            return GLib.SOURCE_REMOVE;
        });
    }

    // Windows of apps that can be seen on this workspace.
    _all() {
        return global.get_window_actors().map(a => a.meta_window).filter(w =>
            w && !w.minimized && KINDS.includes(w.get_window_type()) && !w.is_override_redirect() &&
            !w.is_skip_taskbar() && w.showing_on_its_workspace());
    }

    _list() {
        const front = global.display.focus_window;
        return this._all().filter(w => w.located_on_workspace(global.workspace_manager.get_active_workspace())).map(w => {
            const r = w.get_frame_rect();
            return [Math.max(w.get_pid(), 0), r.x, r.y, r.width, r.height, w.is_fullscreen(), w === front];
        });
    }

    Windows() {
        return this._list();
    }

    // Brings up the window that was used last, of the first process that has one.
    Raise(pids) {
        const all = global.display.get_tab_list(Meta.TabList.NORMAL_ALL, null);
        const mine = pids.map(pid => all.find(w => w.get_pid() === pid)).find(w => w);
        if (mine)
            Main.activateWindow(mine);
        return !!mine;
    }

    // The process that made a call. The bus never gives a name out twice.
    async _pid(sender) {
        if (this._asker[0] !== sender) {
            const pid = await new Promise((done, fail) => Gio.DBus.session.call(
                'org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'GetConnectionUnixProcessID',
                new GLib.Variant('(s)', [sender]), new GLib.VariantType('(u)'), Gio.DBusCallFlags.NONE, -1, null,
                (bus, told) => {
                    try {
                        done(bus.call_finish(told).deepUnpack()[0]);
                    } catch (e) {
                        fail(e);
                    }
                }));
            this._asker = [sender, pid];
        }
        return this._asker[1];
    }

    // A small picture of what is behind the island, without it, as PNG.
    async LookAsync([x, y, width, height], call) {
        try {
            const pid = await this._pid(call.get_sender());
            const mine = global.get_window_actors().filter(a =>
                a.meta_window?.is_override_redirect() && a.meta_window.get_wm_class() === 'Skylight' &&
                a.meta_window.get_pid() === pid);
            const asked = new Mtk.Rectangle({x, y, width, height});
            if (!mine.some(a => a.meta_window.get_frame_rect().contains_rect(asked)))
                throw new Error('not behind the island');
            const [seen, place] = asked.intersect(new Mtk.Rectangle({x: 0, y: 0, width: global.stage.width, height: global.stage.height}));
            if (!seen)
                throw new Error('not on the screen');
            // Left out of this one picture only. This does not redraw anything.
            mine.forEach(a => a.set_opacity_override(0));
            // From GNOME 50 on it also takes colours, before the flags. None means those of the screen.
            const colours = global.stage.paint_to_content.length > 3 ? [null] : [];
            let content;
            try {
                content = global.stage.paint_to_content(place, 1 / LESS, ...colours, Clutter.PaintFlag.NO_CURSORS);
            } finally {
                mine.forEach(a => a.set_opacity_override(-1));
            }
            const picture = content.get_texture();
            const stream = Gio.MemoryOutputStream.new_resizable();
            await Shell.Screenshot.composite_to_stream(
                picture, 0, 0, picture.get_width(), picture.get_height(), 1, null, 0, 0, 1, stream);
            stream.close(null);
            call.return_value(GLib.Variant.new_tuple([
                GLib.Variant.new_from_bytes(new GLib.VariantType('ay'), stream.steal_as_bytes(), true),
            ]));
        } catch (e) {
            call.return_dbus_error(`${NAME}.Failed`, `${e.message}`);
        }
    }
}
