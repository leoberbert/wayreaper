# Compatibility

Legend: **Real** = exercised on a real compositor. **Simulated** = tested only against a fake IPC server or mock. **-** = not implemented / not evaluated.

| Compositor | List | Focused | Pick (click) | Graceful close | Terminate / kill | Inspect | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Niri 26.04 | Real | Real | Real | Real | Real | Real | see below |
| KDE Plasma 6.7.4 | Real | Real | Real | Real | Real (process-level) | Real | see below |
| GNOME Shell 50.1 (extension) | Real | Real | Real | Real | Real | Real | see [GNOME.md](GNOME.md) |
| Hyprland 0.56.2 | Real | Real | Real (overlay) | Real | Real | Real | see below |
| Sway 1.12 (swayfx 0.6) | Real | Real | Real (overlay) | Real | Real (process-level) | Real | see below |
| COSMIC (Pop!_OS 26.04) | Real | Real | Real (overlay) | Real | Refused: no PID | Partial | see below |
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

## Hyprland

Validated on Hyprland 0.56.2 (Garuda, VM), 2026-12-21:

- `scripts/smoke.sh` passed 9/9 (doctor, `--focused` dry-run, graceful close, `--disconnect`, SIGTERM with `--timeout`, `--force`, `--list --json`).
- Click-to-pick through wayreaper's own overlay returned the clicked window; Esc cancelled with exit 6 and the overlay left no layer behind.

Hyprland specifics:

- IPC: `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock`; requests `j/version`, `j/clients`, `j/monitors`, `j/activewindow`, `dispatch ...`. The PID is Hyprland's own (`SO_PEERCRED`); `xwayland` flags X11 clients.
- Hyprland has no request that only picks a window (`hyprctl kill` picks and kills at once), so wayreaper shows a transparent `wlr-layer-shell` overlay per monitor, outlines the window under the pointer and returns the click. Hyprland reports no stacking order, so floating windows are treated as above tiled ones, then by focus recency. Overlapping windows can therefore resolve differently than they look.
- Dispatchers changed in **0.55**: they are Lua expressions (`hl.dsp.window.close({ window = "address:0x..." })`). Older versions use `closewindow address:0x...`; that path is covered by the fake-socket tests only and **not validated** on a real pre-0.55 Hyprland.
- `--disconnect` is `hl.dsp.window.kill`, which ends the window's process (0.55+). wayreaper runs its safety gate first, as for GNOME.
- Highlight and crosshair cursor: confirmed by eye in the VM (red outline follows the hovered window, cursor becomes a crosshair, Esc cancels). The cursor needs `wp-cursor-shape`; without it the default cursor stays.
- Addresses are checked against `0x<hex>` before being put into a dispatcher.

## Sway

Validated on swayfx 0.6 (based on sway 1.12.0, Garuda, VM), 2026-12-21:

- `scripts/smoke.sh` passed 9/9 (doctor, `--focused` dry-run, graceful close, `--disconnect` refused with exit 4, SIGTERM with `--timeout`, `--force`, `--list --json`).
- Click-to-pick through wayreaper's overlay returned the clicked window, including a floating one stacked over tiled ones, and warned that another two windows share the same process (`footclient` windows all belong to one foot server).

Sway specifics:

- IPC: `$SWAYSOCK`, the i3-ipc binary protocol (`GET_TREE`, `GET_OUTPUTS`, `GET_VERSION`, `RUN_COMMAND`). The PID is Sway's; windows without `app_id` are XWayland and their PID is claimed by the X client (shown as `Client: x11`).
- No pick request exists, so the click uses the layer-shell overlay (see Hyprland). Stacking is inferred: floating before tiled, then by focus recency.
- Close is `[con_id=N] kill` with N parsed as a number. Sway has no client disconnect, so `--disconnect` exits 4.
- The scratchpad (`__i3_scratch`) windows are listed but never offered to the click picker (not visible).
- `--version` shows what Sway calls its version (`0.6` for swayfx).
- Confirmed by eye in the VM: the crosshair cursor, the red outline following the hovered window, and Esc cancelling. The cursor needs `wp-cursor-shape`; without it the default cursor stays.

## Flatpak

Built from `packaging/flatpak` and run on Niri 26.04 (CachyOS), 2026-12-21, with `--filesystem=$NIRI_SOCKET`:

- `--doctor` reports `Sandbox: Flatpak (process actions disabled, --graceful only)` and a working Niri backend.
- On a disposable Alacritty window: SIGTERM and `--force` were **refused with exit 4** and the process stayed alive; `--graceful --dry-run` sent nothing; `--graceful` closed the window.
- Without the socket override the Niri backend is unavailable ("cannot connect"): the sandbox cannot see the file.
- The first run found a bug now fixed: `SO_PEERCRED` on the compositor socket fails across PID namespaces, which broke even `--graceful`. It now reports no compositor PID instead.
- Not exercised in the sandbox: COSMIC, GNOME, Hyprland, and launching from the menu entry. KDE cannot work there (see [FLATPAK.md](FLATPAK.md)).

## COSMIC

Validated on `cosmic-comp` from Pop!_OS 26.04 (live session, VM), 2026-12-21:

- `--doctor` detects `cosmic` and reports the `cosmic-comp` PID (`SO_PEERCRED` on the Wayland socket).
- `--list`, `--focused --inspect`, `--list --json`: title, app id, monitor, size, position and focus.
- `--focused --graceful` closed a disposable COSMIC Text Editor window; `--dry-run` sent nothing.
- Click-to-pick through wayreaper's overlay (crosshair and red outline confirmed by eye) returned the clicked window, and Esc cancelled it (seen by eye; the exit code was not captured).

COSMIC specifics:

- Protocols: `ext-foreign-toplevel-list-v1` (identifier, title, app id), `zcosmic_toplevel_info_v1` v3 (state, geometry) and `zcosmic_toplevel_manager_v1` (close), through the `cosmic-protocols` crate. `cosmic-comp` has no `wlr-foreign-toplevel-management`.
- **No protocol reports a PID.** Windows show `PID -`, `--inspect` has no process details, and SIGTERM, `--force` and `--escalate` are refused with exit 4 ("use --graceful instead"); wayreaper never guesses a PID from the app id. A frozen application that ignores a close request cannot be ended on COSMIC with wayreaper yet.
- Plain `wayreaper` (SIGTERM) therefore fails after the click; bind keys with `wayreaper --graceful --notify`.
- Geometry is relative to each output; wayreaper adds the output origin from `wl_output`. A window on several outputs uses the first reported one.
- `cosmic-comp` sends toplevel state on its next loop turn, after `sync` replies, so wayreaper waits for it (up to 2 s) instead of counting roundtrips. A listing took 0.3 s in the VM.
- Stacking is not reported; the click picker puts the focused window first, then the listing order. Minimized windows are not offered. Overlapping windows can resolve differently than they look.
- The close request is sent only if the compositor advertises the `close` capability; the protocol says unsupported requests are ignored, which would make "sent" a lie.
- Automated tests cover the mapping (states, per-output geometry, click targets) on plain data; there is no fake Wayland server, so the protocol exchange is covered only by the VM run above.
- Unconfirmed: other `cosmic-comp` versions, multi-monitor layouts, XWayland windows.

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
