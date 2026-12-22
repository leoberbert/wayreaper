<div align="center">

<img src="assets/icons/wayreaper.png" alt="WayReaper" width="180">

# WayReaper

### Point. Click. Reap.
**The missing `xkill` for Wayland.**

[![CI](https://github.com/leoberbert/wayreaper/actions/workflows/ci.yml/badge.svg)](https://github.com/leoberbert/wayreaper/actions/workflows/ci.yml)
![Rust](https://img.shields.io/badge/Rust-2024-FF454E?logo=rust&logoColor=white&labelColor=11151D)
![Wayland](https://img.shields.io/badge/Wayland-native-A4AFBF?labelColor=11151D)
![Linux](https://img.shields.io/badge/Linux-x86__64%20%7C%20ARM64-A4AFBF?logo=linux&logoColor=white&labelColor=11151D)
![License](https://img.shields.io/badge/License-MIT-76E4D0?labelColor=11151D)

<sub>No daemon · No root · No GUI toolkit · No telemetry · One small binary</sub>

</div>

---

An app froze and you can't close it? On X11 you ran `xkill` and clicked. On Wayland that never had a universal answer.

**WayReaper** brings it back: run it, click the window, done. It asks your compositor which window you clicked, checks that the process behind it is safe to touch, and ends it.

```console
$ wayreaper --timeout 3
Application:    virt-manager
Title:          Virtual Machine Manager
PID:            220050 (python3)
Action:         terminate (SIGTERM)
Result:         SIGTERM sent; process exited
```

> [!NOTE]
> **v0.1.0 in development.** **Niri** (full), **KDE Plasma**, **Hyprland**, **Sway** and **GNOME** (needs a small [Shell extension](docs/GNOME.md)) are implemented. Other compositors are detected by `--doctor` but not implemented yet. See [compatibility](docs/COMPATIBILITY.md).

## Highlights

|  |  |
| --- | --- |
| 🎯 **Native click-to-pick** | The compositor drives the selection. No overlay, no input snooping, no privileges. |
| 🛡️ **Safe by default** | pidfd-pinned targets, owner checks, and the compositor, its ancestors, PID 1 and kernel threads are untouchable. |
| 🪜 **Explicit escalation** | `SIGTERM` by default. `SIGKILL` only with `--force` or `--escalate`. Never silently. |
| 🧾 **Honest reporting** | "signal sent" and "process exited" are different results. Dry runs say so. |
| 🩺 **`--doctor`** | Shows what is actually available in *your* session, not what is theoretically possible. |
| 🤖 **Script-friendly** | `--json` output, stable exit codes, `NO_COLOR` respected. |

## Usage

```bash
wayreaper                          # click a window -> SIGTERM its process
wayreaper --graceful               # click a window -> ask the compositor to close it
wayreaper --force                  # click a window -> SIGKILL its process
wayreaper --disconnect             # click a window -> the compositor kills its client, like xkill (GNOME)
wayreaper --timeout 3 --escalate   # SIGTERM, wait 3s, SIGKILL only if still running
wayreaper --focused                # act on the focused window instead of clicking
wayreaper --notify                 # also show the result as a desktop notification (for key bindings)
wayreaper --dry-run                # select and validate, send nothing
wayreaper --inspect                # click a window -> window and process details
wayreaper --list [--json]          # list windows
wayreaper --doctor [--json]        # diagnose this session
wayreaper --backend niri           # skip auto-detection
```

Bind it to a key. For Niri (`config.kdl`):

```kdl
binds {
    Mod+Shift+K { spawn "wayreaper"; }
}
```

### Key bindings

When wayreaper is started from a shortcut nobody sees its terminal output. Add `--notify` and the result (or the error) shows up as a desktop notification instead:

```kdl
Mod+Shift+K { spawn "wayreaper" "--notify"; }   // Niri
```

The notification says what actually happened: signal sent versus process exited, a process that survived (urgent), a refused target, an unavailable backend. Cancelling with Esc is silent. It needs a notification service on the session bus (`org.freedesktop.Notifications`: mako, dunst, swaync, GNOME, KDE, noctalia...); if there is none, wayreaper prints one line to stderr and the operation is unaffected. `--notify` works with the actions, not with `--list`, `--inspect` or `--doctor`.

### Three ways to end a window

| Flag | What happens | Use when |
| --- | --- | --- |
| `--graceful` | The compositor is asked to close the window. The app may prompt to save or refuse. | The app still responds |
| *(default)* | `SIGTERM` to the owning process | The app is stuck |
| `--force` | `SIGKILL` to the owning process | Nothing else works |
| `--disconnect` | The compositor itself ends the window's client (GNOME only for now). WayReaper runs its safety checks first, then asks; it sends no signal itself | You want the compositor's own xkill |

> [!WARNING]
> Process-level actions end **all** windows of that process and lose unsaved data. WayReaper warns when it sees other windows sharing the process.
> It never falls back to the focused window if interactive selection is unavailable.

<details>
<summary><b>Exit codes</b></summary>

| Code | Meaning |
| --- | --- |
| 0 | Success |
| 1 | Communication error or the target disappeared |
| 2 | Usage error |
| 3 | No usable backend |
| 4 | Not supported by the backend |
| 5 | Blocked by a safety check |
| 6 | Cancelled by the user (Esc) |
| 7 | Signal delivered but the process was still running |

</details>

## Compatibility

| Compositor | Status |
| --- | --- |
| **Niri** | ✅ list · focused · click-to-pick · graceful close · terminate/kill · inspect (validated on 26.04) |
| **KDE Plasma** | ✅ list · focused · click-to-pick · graceful close · terminate/kill · inspect (validated on 6.7.4) |
| **GNOME** (via [extension](docs/GNOME.md)) | ✅ list · focused · click-to-pick · graceful close · terminate/kill · inspect (validated on Shell 50.1, including crosshair and red outline) |
| **Hyprland** | ✅ list · focused · click-to-pick · graceful close · terminate/kill · disconnect · inspect (validated on 0.56.2; click drawn by wayreaper with layer-shell) |
| **Sway** | ✅ list · focused · click-to-pick · graceful close · terminate/kill · inspect (validated on a swayfx 0.6 build of sway 1.12; no `--disconnect`) |
| **COSMIC** | ⚠️ list · focused · click-to-pick · graceful close · inspect (validated on Pop!_OS 26.04). **No PID:** terminate/kill are refused, use `--graceful` |
| X11/XWayland | 🚧 planned, not implemented |

No universal support is claimed. Evidence per feature: [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md).

A Flatpak build exists but is a reduced edition (close requests only; the sandbox hides host PIDs): [docs/FLATPAK.md](docs/FLATPAK.md).

## How it stays safe

```mermaid
flowchart LR
    A[Click] --> B[Compositor returns window + PID]
    B --> C[pidfd_open and identity check]
    C --> D{Safety gate}
    D -- blocked --> X[Refuse, exit 5]
    D -- ok --> E[Window still exists with same PID?]
    E -- no --> Y[Refuse, exit 1]
    E -- yes --> F[Signal through the pidfd]
    F --> G[Report sent vs exited]
```

A recycled PID can never be hit, because the signal goes through the pidfd. Full threat model and limits: [docs/SECURITY.md](docs/SECURITY.md).

## Install

```bash
git clone https://github.com/leoberbert/wayreaper
cd wayreaper
cargo build --release
install -Dm755 target/release/wayreaper ~/.local/bin/wayreaper
```

Needs Linux and a recent stable Rust toolchain. Step by step, with `PATH` setup for bash/zsh/fish, `/usr/local/bin`, key bindings and uninstall: **[docs/INSTALL.md](docs/INSTALL.md)**. AUR, COPR and DEB/RPM packages are planned, not available yet.

## Development

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
```

Tests only ever signal disposable child processes. `scripts/smoke.sh` exercises a binary against the live session using disposable windows. Read [AGENTS.md](AGENTS.md), [architecture](docs/ARCHITECTURE.md) and the [roadmap](docs/ROADMAP.md) before contributing; adding a compositor backend is the most valuable contribution.

---

<div align="center">

MIT licensed · Made by [Leonardo Berbert](https://github.com/leoberbert)

</div>
