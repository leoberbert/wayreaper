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

1. GNOME: check other Shell versions.
2. Contract test shared by every backend, then Sway (i3-compatible IPC; no native interactive pick expected). Not started; no Sway available yet.
3. More compositors, chosen by the same criterion as Niri: native pick, PID, targeted close (Hyprland, COSMIC).
4. X11/XWayland backend.
5. Extended inspector (CPU, memory, process tree).
6. Packaging: AUR, COPR, DEB/RPM, GitHub release binaries (x86_64, ARM64).
7. Optional GUI (Iced) only after the core is solid.
