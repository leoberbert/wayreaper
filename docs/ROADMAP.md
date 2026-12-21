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

1. Research and implement a second compositor, chosen by the same criterion as Niri: native pick, PID, targeted close (candidates: Hyprland, KDE Plasma, Sway, GNOME, COSMIC).
2. Visual feedback where a compositor allows it (highlight, cursor).
3. X11/XWayland backend.
4. Extended inspector (CPU, memory, process tree).
5. Packaging: AUR, COPR, DEB/RPM, GitHub release binaries (x86_64, ARM64).
6. Optional GUI (Iced) only after the core is solid.
