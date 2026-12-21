# Compatibility

Legend: **Real** = exercised on a real compositor. **Simulated** = tested only against a fake IPC server or mock. **-** = not implemented / not evaluated.

| Compositor | List | Focused | Pick (click) | Graceful close | Terminate / kill | Inspect | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Niri 26.04 | Real | Real | Real | Real | Real | Real | see below |
| KDE Plasma 6.7.4 | Real | Real | Real | Real | Real (process-level) | Real | see below |
| GNOME Shell 50.1 (extension) | Real | Real | Real | Real | Real | Real | see [GNOME.md](GNOME.md) |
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

## GNOME

Tested on Ubuntu 26.04, GNOME Shell 50.1, in a VM, 2026-12-21. Because a new extension is only loaded at login on Wayland, the first runs used a **headless GNOME Shell with its own D-Bus session** (`gnome-shell --headless --wayland`), with the extension enabled and a Ptyxis window as the target. `scripts/smoke.sh` passed 8/8 there (doctor, `--focused` dry-run, graceful close, SIGTERM with `--timeout`, `--force`, `--list --json`).

Then validated by hand in the real logged-in session: click-to-pick, the crosshair cursor, the red outline on the hovered window, and Esc cancelling. `--disconnect` (`Meta.Window.kill()`) was validated by hand on a native Wayland window (Text Editor) and an XWayland window (xmessage): both processes were killed by the compositor. Native `Introspect.GetWindows` is access-denied and `Eval` is disabled, hence the extension. See [GNOME.md](GNOME.md).

## KDE Plasma

Validated on KWin 6.7.4 (BigLinux live, Wayland) in a VM, 2026-12-21:

- `--doctor` detects `kde` and reports the KWin PID (from the D-Bus connection owner).
- `--inspect` on a clicked Konsole window: PID, executable, owner, size and position.
- Click + `--timeout 5` (SIGTERM, exit confirmed), click + `--force` (SIGKILL), Esc cancel (exit 6).
- `--list`, `--focused` and `--graceful` through a short KWin script (below); `scripts/smoke.sh` passed 9/9 in the live session (doctor, `--focused` dry-run, graceful close, SIGTERM with `--timeout`, `--force`, `--list --json`, `--disconnect` refused with exit 4).

KDE specifics:

- Interface: `org.kde.KWin` at `/KWin`. `queryWindowInfo` is a native interactive pick returning PID, UUID, class, caption and geometry; Esc raises `org.kde.KWin.Error.UserCancel`. `getWindowInfo(uuid)` re-checks a window and returns an empty map for an unknown UUID.
- `killWindow` also exists (KWin's own interactive xkill) but is not used: wayreaper keeps the pidfd and safety path common to all backends.
- No D-Bus method lists windows, reports the focused one or closes one by id, so wayreaper runs a short KWin script for those. It is written to `$XDG_RUNTIME_DIR` (mode 0600), loaded through `org.kde.kwin.Scripting`, reports back by calling a temporary service owned by the wayreaper process, and is unloaded and deleted right after (5 s timeout). Nothing stays installed and no KWin setting changes. Window ids reach the script only if they are UUID characters.
- Pick (`queryWindowInfo`) does not report focus; list and focused do.
- `--disconnect` is not available (`killWindow` is interactive only).
- Unconfirmed: whether `queryWindowInfo` PIDs are compositor-verified for XWayland windows. [INFERENCE]

Niri specifics:

- IPC: `$NIRI_SOCKET`, newline-delimited JSON. Used requests: `Version`, `Windows`, `Workspaces`, `FocusedWindow`, `PickWindow`, `Action(CloseWindow{id})`.
- Niri reports window PIDs; `close-window` accepts an explicit window id.
- Niri has no "kill client" action, so `disconnect_client` is `not supported by compositor`; forceful termination is process-level.
- Geometry: window size only, no absolute position.
- Highlight and custom cursor: not drawn by WayReaper (`not implemented`); the pick UI is Niri's own.
- No client-type (Wayland vs XWayland) information is exposed, so it is not reported.
