# Research

Only what was verified is stated as fact.

## Name

2026-12-21: `wayreaper` returned 404 on crates.io, no result on the AUR RPC search, and the only GitHub repository with that name is this one. Earlier projects with similar purposes: WKill, WayKill (mikahama/waykill), WForce.

## Niri (verified locally, 26.04 8ed0da4)

- `niri msg pick-window` exists: the compositor drives the click and returns the window. This is the same `PickWindow` IPC request wayreaper uses; it removes the need for a layer-shell overlay or input capture.
- `niri msg windows` / `focused-window` return id, title, app_id, **pid**, workspace id, size. Workspaces return id, idx, name, output.
- `niri msg action close-window --id <ID>` closes a specific window.
- No action exists to kill a client; process signals are required for forceful termination.
- Socket: `$NIRI_SOCKET`; the protocol is one JSON request per line, reply `{"Ok": ...}` or `{"Err": "..."}`. Observed replies are the fixtures in `tests/niri_ipc.rs`.

Decision: Niri is the first backend because it gives native interactive selection, PIDs and targeted close with no privileges, which is the closest-to-xkill experience with the least risk.

## KDE/KWin (verified in a VM, KWin 6.7.4)

`org.kde.KWin /KWin` exposes `queryWindowInfo` (interactive pick), `getWindowInfo(uuid)`, `killWindow` (interactive), `activeOutputName`, `supportInformation`. `org.kde.kwin.Scripting` loads scripts (`loadScript(path, name)`, then `/Scripting/Script<id>` `run`, then `unloadScript(name)`); inside a script `workspace.windowList()`, `workspace.activeWindow`, `window.closeWindow()` and `callDBus()` are what wayreaper uses to list, find the focused window and close. See [COMPATIBILITY.md](COMPATIBILITY.md).

## GNOME Shell 50.1 (verified in a VM)

`org.gnome.Shell.Introspect.GetWindows` returns `AccessDenied`; `org.gnome.Shell.Eval` returns `(false, '')`; no public pick or close-by-id API was found. A Shell extension is the only route found, so wayreaper ships one (see [GNOME.md](GNOME.md)). Not examined in depth: the `org.gnome.Mutter.*` services and the screencast portal. [INFERENCE: they do not give PIDs.]

## Prior art (reviewed 2026-12-21)

- **[waykill](https://github.com/mikahama/waykill)** (MIT): force-closes the *focused* window on GNOME, Sway, Hyprland and KDE. GNOME goes through a Shell extension exposing the active PID. Its safety check is a list of process names, which wayreaper deliberately does not rely on. Ideas worth keeping: desktop notifications for runs without a terminal; falling back to the app's PIDs when a window has none.
- **[gnome-shell-point-click-kill](https://github.com/blurayne/gnome-shell-point-click-kill)** (no license file, so no code was used): pick mode with crosshair and highlight, plus `Meta.Window.kill()`. That API is what wayreaper's `--disconnect` uses. Tested on Shell 50.1: it SIGKILLs the client process, it does not merely drop the connection. It also documents that new extensions are only picked up at login on Wayland, and that extensions.gnome.org rejects AI-generated code.

## Hyprland 0.56.2 (verified in a VM)

`hyprctl` is a thin client of `.socket.sock`. `hyprctl kill` is an interactive kill-mode, so there is no pick-only request. Since 0.55 the config and dispatchers are Lua (`hl.dispatch`, `hl.dsp.window.close/kill/signal`); `dispatch <lua expression>` over the socket evaluates them. Source for the new API: the Hyprland wiki (dispatchers, hyprctl) and the migration reference in `dabstractor/hyprland-lua-migration`.

## Sway (swayfx 0.6 / sway 1.12, verified in a VM)

`get_tree` gives id, `pid`, `app_id` (null for XWayland, whose `window_properties.class` is used), `rect`, `visible`, per-container `focus` order; scratchpad windows sit under the `__i3` pseudo output. `RUN_COMMAND "[con_id=N] kill"` closes a window and reports `success` per command. Nothing picks a window with the mouse.

## Not yet researched

COSMIC, X11/XWayland, `ext-foreign-toplevel-list-v1`, `wlr-foreign-toplevel-management`, XDG portals. The relevant questions for each: can the compositor drive an interactive pick, does it expose PIDs, and is there a targeted close. These are tracked in [ROADMAP.md](ROADMAP.md); nothing is assumed in the meantime.
