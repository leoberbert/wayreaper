# Roadmap

## v0.1.0 (in progress)

- [x] CLI, exit codes, `--json`, `NO_COLOR`
- [x] Environment detection verified by connecting
- [x] `--doctor`
- [x] Process identity (pidfd) and safety gate
- [x] Niri backend: list, focused, pick, close, inspect
- [x] Graceful / SIGTERM / SIGKILL / explicit escalation
- [x] Validate click-to-pick and Esc cancel on a real Niri session
- [ ] Shell completions and man page
- [ ] Benchmarks (startup time, RSS) before quoting numbers

## Next

1. KDE: list, focused and graceful close through a KWin script.
2. GNOME: check other Shell versions; validate `--disconnect` by hand and with XWayland windows.
3. Contract test shared by every backend, then Sway (i3-compatible IPC; no native interactive pick expected). Not started; no Sway available yet.
4. More compositors, chosen by the same criterion as Niri: native pick, PID, targeted close (Hyprland, COSMIC).
5. X11/XWayland backend.
6. Extended inspector (CPU, memory, process tree).
7. Packaging: AUR, COPR, DEB/RPM, GitHub release binaries (x86_64, ARM64).
8. Optional GUI (Iced) only after the core is solid.
