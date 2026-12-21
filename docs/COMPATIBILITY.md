# Compatibility

Legend: **Real** = exercised on a real compositor. **Simulated** = tested only against a fake IPC server or mock. **-** = not implemented / not evaluated.

| Compositor | List | Focused | Pick (click) | Graceful close | Terminate / kill | Inspect | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Niri 26.04 | Real | Real | Real | Real | Real | Real | see below |
| KDE Plasma | - | - | - | - | - | - | not evaluated |
| GNOME | - | - | - | - | - | - | not evaluated |
| Hyprland | - | - | - | - | - | - | not evaluated |
| Sway | - | - | - | - | - | - | not evaluated |
| COSMIC | - | - | - | - | - | - | not evaluated |
| X11 / XWayland | - | - | - | - | - | - | not evaluated |

No universal compatibility is claimed.

## Niri

Validated on Niri 26.04 (8ed0da4), CachyOS, 2026-12-21:

- `--doctor`, `--list`, `--inspect --focused`, `--list --json` against the live socket.
- `--focused` with `--dry-run`, `--timeout 3`, `--graceful` and `--force` on a disposable Alacritty window. Each behaved as documented; the window disappeared and nothing else was touched.

- Click-to-pick (`wayreaper --dry-run`) returned the clicked window (virt-manager); Esc returned "selection cancelled" with exit code 6 and nothing sent.

Niri specifics:

- IPC: `$NIRI_SOCKET`, newline-delimited JSON. Used requests: `Version`, `Windows`, `Workspaces`, `FocusedWindow`, `PickWindow`, `Action(CloseWindow{id})`.
- Niri reports window PIDs; `close-window` accepts an explicit window id.
- Niri has no "kill client" action, so `disconnect_client` is `not supported by compositor`; forceful termination is process-level.
- Geometry: window size only, no absolute position.
- Highlight and custom cursor: not drawn by WayReaper (`not implemented`); the pick UI is Niri's own.
- No client-type (Wayland vs XWayland) information is exposed, so it is not reported.
