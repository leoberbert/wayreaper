// WayReaper Bridge: a small, optional GNOME Shell extension for the wayreaper CLI.
//
// GNOME exposes no public API to list windows with their PID, pick one with the mouse,
// or close one by id (org.gnome.Shell.Introspect is restricted and Eval is disabled).
// This extension provides exactly those three things on the session bus, nothing else:
//
//   name   org.wayreaper.Shell
//   path   /org/wayreaper/Shell
//   iface  org.wayreaper.Shell1
//
// It never signals processes itself. Close() is a normal Meta.Window.delete() request;
// Kill() is Meta.Window.kill(), the compositor's own xkill, which ends the window's client.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const BUS_NAME = 'org.wayreaper.Shell';
const OBJECT_PATH = '/org/wayreaper/Shell';
const PICK_TIMEOUT_SECONDS = 120;

const INTERFACE_XML = `
<node>
  <interface name="org.wayreaper.Shell1">
    <method name="ListWindows">
      <arg type="s" direction="out" name="windows"/>
    </method>
    <method name="GetWindow">
      <arg type="t" direction="in" name="id"/>
      <arg type="s" direction="out" name="window"/>
    </method>
    <method name="Pick">
      <arg type="s" direction="out" name="window"/>
    </method>
    <method name="Close">
      <arg type="t" direction="in" name="id"/>
    </method>
    <method name="Kill">
      <arg type="t" direction="in" name="id"/>
    </method>
    <property name="Version" type="s" access="read"/>
  </interface>
</node>`;

const LISTED_TYPES = [
    Meta.WindowType.NORMAL,
    Meta.WindowType.DIALOG,
    Meta.WindowType.MODAL_DIALOG,
];

function isCandidate(win) {
    return !win.is_override_redirect() && LISTED_TYPES.includes(win.get_window_type());
}

function allWindows() {
    return global.get_window_actors()
        .map(actor => actor.meta_window)
        .filter(win => win && isCandidate(win));
}

function describe(win) {
    const rect = win.get_frame_rect();
    const workspace = win.get_workspace();
    const pid = win.get_pid();
    return {
        id: win.get_id(),
        pid: pid > 0 ? pid : null,
        app_id: win.get_gtk_application_id() || win.get_wm_class() || null,
        title: win.get_title() || null,
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        focused: win.has_focus(),
        workspace: workspace ? workspace.index() : null,
        monitor: win.get_monitor(),
        // 'wayland': PID comes from the compositor's client credentials.
        // 'x11': PID is whatever the X client claimed in _NET_WM_PID.
        client: win.get_client_type() === Meta.WindowClientType.WAYLAND ? 'wayland' : 'x11',
    };
}

function findWindow(id) {
    return allWindows().find(win => win.get_id() === id) ?? null;
}

/** Topmost visible window under (x, y) on the active workspace. */
function windowAt(x, y) {
    const workspace = global.workspace_manager.get_active_workspace();
    const stacked = global.display.sort_windows_by_stacking(allWindows());
    for (let i = stacked.length - 1; i >= 0; i--) {
        const win = stacked[i];
        if (win.minimized || !win.located_on_workspace(workspace))
            continue;
        const r = win.get_frame_rect();
        if (x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
            return win;
    }
    return null;
}

class Picker {
    constructor(onDone) {
        this._onDone = onDone;
        this._finished = false;
        this._hover = null;

        this._overlay = new St.Widget({
            reactive: true,
            x: 0,
            y: 0,
            width: global.stage.width,
            height: global.stage.height,
        });
        this._frame = new St.Widget({
            style: 'border: 3px solid #ff454e; background-color: rgba(255, 69, 78, 0.12);',
            visible: false,
        });
        this._overlay.add_child(this._frame);
        Main.uiGroup.add_child(this._overlay);

        this._grab = Main.pushModal(this._overlay);
        if (!this._grab) {
            this._overlay.destroy();
            throw new Error('could not grab input');
        }

        this._overlay.set_cursor_type(Clutter.CursorType.CROSSHAIR);
        this._overlay.connect('motion-event', (_actor, event) => {
            const [x, y] = event.get_coords();
            this._highlight(windowAt(x, y));
            return Clutter.EVENT_STOP;
        });
        this._overlay.connect('button-press-event', (_actor, event) => {
            if (event.get_button() === Clutter.BUTTON_PRIMARY) {
                const [x, y] = event.get_coords();
                this._finish(windowAt(x, y));
            } else {
                this._finish(null);
            }
            return Clutter.EVENT_STOP;
        });
        this._overlay.connect('key-press-event', (_actor, event) => {
            if (event.get_key_symbol() === Clutter.KEY_Escape)
                this._finish(null);
            return Clutter.EVENT_STOP;
        });

        this._timeout = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, PICK_TIMEOUT_SECONDS, () => {
            this._timeout = 0;
            this._finish(null);
            return GLib.SOURCE_REMOVE;
        });
    }

    _highlight(win) {
        this._hover = win;
        if (!win) {
            this._frame.hide();
            return;
        }
        const r = win.get_frame_rect();
        this._frame.set_position(r.x, r.y);
        this._frame.set_size(r.width, r.height);
        this._frame.show();
    }

    _finish(win) {
        if (this._finished)
            return;
        this._finished = true;
        this.destroy();
        this._onDone(win);
    }

    destroy() {
        if (this._timeout) {
            GLib.source_remove(this._timeout);
            this._timeout = 0;
        }
        if (this._grab) {
            Main.popModal(this._grab);
            this._grab = null;
        }
        if (this._overlay) {
            this._overlay.destroy();
            this._overlay = null;
        }
    }

    cancel() {
        this._finish(null);
    }
}

export default class WayReaperBridge extends Extension {
    enable() {
        this._picker = null;
        this._dbus = Gio.DBusExportedObject.wrapJSObject(INTERFACE_XML, this);
        this._dbus.export(Gio.DBus.session, OBJECT_PATH);
        this._ownerId = Gio.bus_own_name_on_connection(
            Gio.DBus.session, BUS_NAME, Gio.BusNameOwnerFlags.NONE, null, null);
    }

    disable() {
        this._picker?.cancel();
        this._picker = null;
        if (this._ownerId) {
            Gio.bus_unown_name(this._ownerId);
            this._ownerId = 0;
        }
        this._dbus?.unexport();
        this._dbus = null;
    }

    get Version() {
        return '1';
    }

    ListWindowsAsync(_params, invocation) {
        invocation.return_value(new GLib.Variant('(s)', [JSON.stringify(allWindows().map(describe))]));
    }

    GetWindowAsync([id], invocation) {
        const win = findWindow(id);
        invocation.return_value(new GLib.Variant('(s)', [win ? JSON.stringify(describe(win)) : '']));
    }

    PickAsync(_params, invocation) {
        if (this._picker) {
            invocation.return_dbus_error('org.wayreaper.Error.Busy', 'a pick is already in progress');
            return;
        }
        try {
            this._picker = new Picker(win => {
                this._picker = null;
                if (win)
                    invocation.return_value(new GLib.Variant('(s)', [JSON.stringify(describe(win))]));
                else
                    invocation.return_dbus_error('org.wayreaper.Error.Cancelled', 'selection cancelled');
            });
        } catch (e) {
            this._picker = null;
            invocation.return_dbus_error('org.wayreaper.Error.Failed', String(e.message ?? e));
        }
    }

    CloseAsync([id], invocation) {
        const win = findWindow(id);
        if (!win) {
            invocation.return_dbus_error('org.wayreaper.Error.NoSuchWindow', `no window with id ${id}`);
            return;
        }
        win.delete(global.get_current_time());
        invocation.return_value(null);
    }

    KillAsync([id], invocation) {
        const win = findWindow(id);
        if (!win) {
            invocation.return_dbus_error('org.wayreaper.Error.NoSuchWindow', `no window with id ${id}`);
            return;
        }
        win.kill();
        invocation.return_value(null);
    }
}
