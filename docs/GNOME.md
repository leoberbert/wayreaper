# GNOME support

GNOME offers no public API to list windows with their PID, pick one with the mouse, or close one by id: `org.gnome.Shell.Introspect.GetWindows` answers `AccessDenied` to ordinary clients and `org.gnome.Shell.Eval` is disabled. WayReaper therefore ships a small, **optional** GNOME Shell extension, `wayreaper@leoberbert.github.io`, and talks to it over D-Bus.

The extension only does three things, on the session bus (`org.wayreaper.Shell`, interface `org.wayreaper.Shell1`):

| Method | What it does |
| --- | --- |
| `ListWindows` / `GetWindow(id)` | Normal windows with PID, app id, title, geometry, focus, workspace, client type (`wayland` or `x11`) |
| `Pick` | Crosshair cursor, red outline on the hovered window, left click selects, Esc or right click cancels, 120 s timeout |
| `Close(id)` | A normal close request (`Meta.Window.delete`) |
| `Kill(id)` | `Meta.Window.kill()`: the compositor disconnects the window's client, which is what `xkill` does. Used by `wayreaper --disconnect` |

It never signals processes and has no network or file access. Source: [`integrations/gnome/wayreaper@leoberbert.github.io/`](../integrations/gnome/wayreaper@leoberbert.github.io/extension.js), about 250 lines.

## Install

```bash
mkdir -p ~/.local/share/gnome-shell/extensions
cp -r integrations/gnome/wayreaper@leoberbert.github.io ~/.local/share/gnome-shell/extensions/
```

On Wayland GNOME Shell only discovers new extensions at startup, so **log out and log back in**, then:

```bash
gnome-extensions enable wayreaper@leoberbert.github.io
wayreaper --doctor        # backend gnome: ready
```

If the extension is missing, `wayreaper` says so and exits with code 3.

To remove it: `gnome-extensions disable wayreaper@leoberbert.github.io` and delete the directory.

## Behaviour

- `wayreaper`, `--force`, `--timeout`, `--graceful`, `--focused`, `--list`, `--inspect` all work.
- `--graceful` asks the window to close through the extension. `--disconnect` uses `Meta.Window.kill()` and is the closest thing to `xkill`; it needs no PID, so it is the better choice for XWayland and sandboxed windows. `--force` and the default use WayReaper's normal pidfd path.
- **XWayland windows:** their PID is claimed by the X client (`_NET_WM_PID`), not verified by the compositor. `--inspect` shows `Client: x11 (xwayland)`. WayReaper's safety gate still applies (same owner, not the compositor, and so on), but treat that PID as less trustworthy.
- The extension is installed by hand. It is AI-assisted code, which extensions.gnome.org does not accept, so it is not published there.
- Supported GNOME Shell version: **50** (the one tested). Other versions are not claimed.
