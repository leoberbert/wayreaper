# Roadmap

## v0.1.0 (in progress)

- [x] CLI, exit codes, `--json`, `NO_COLOR`
- [x] Environment detection verified by connecting
- [x] `--doctor`
- [x] Process identity (pidfd) and safety gate
- [x] Niri backend: list, focused, pick, close, inspect
- [x] Graceful / SIGTERM / SIGKILL / explicit escalation
- [x] Validate click-to-pick and Esc cancel on a real Niri session
- [x] `--notify` desktop notifications for key bindings
- [ ] Shell completions and man page
- [ ] Benchmarks (startup time, RSS) before quoting numbers

## Next

1. GNOME: check other Shell versions.
2. Contract test shared by every backend.
3. COSMIC: a way to end an unresponsive application (the protocols report no PID).
4. X11/XWayland backend.
5. Extended inspector (CPU, memory, process tree).
6. Packaging: COPR, DEB/RPM. GitHub release tarballs (x86_64, ARM64) and the AUR package are produced by the Release and Publish AUR workflows ([RELEASING.md](RELEASING.md)); no release has been cut yet, so nothing is published.
7. Optional GUI (Iced) only after the core is solid.
