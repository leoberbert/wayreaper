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

## Not yet researched

KDE/KWin, GNOME/Mutter, Hyprland, Sway, COSMIC, X11/XWayland, `ext-foreign-toplevel-list-v1`, `wlr-foreign-toplevel-management`, XDG portals. The relevant questions for each: can the compositor drive an interactive pick, does it expose PIDs, and is there a targeted close. These are tracked in [ROADMAP.md](ROADMAP.md); nothing is assumed in the meantime.
