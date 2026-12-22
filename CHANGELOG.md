# Changelog

## Unreleased

## 0.1.0 - 2026-12-21

- Initial implementation: CLI, detection, `--doctor`, Niri backend, safe process termination.
- Backends for KDE Plasma, GNOME (Shell extension), Hyprland and Sway; layer-shell click picker.
- `--disconnect` where the compositor can end a client itself.
- `--notify`: show the result or error as a desktop notification.
- COSMIC backend (list, focused, click-to-pick, graceful close). COSMIC reports no PID, so terminate and kill are refused.
- Release workflow: a `vX.Y.Z` tag builds x86_64 and aarch64 tarballs with checksums and publishes a GitHub release (`docs/RELEASING.md`).
- Arch Linux package (`packaging/arch/PKGBUILD`), published to the AUR as `wayreaper` after each release.
- Flatpak (`packaging/flatpak`), a reduced edition: PID-based actions are refused inside the sandbox, `--graceful` only (`docs/FLATPAK.md`). `--doctor` reports the sandbox, and an unreachable compositor socket names the `flatpak override` that grants it.
- The logo is installed as a hicolor icon (48 to 512 px) with a menu entry by the Arch package, the Flatpak and the release tarball.
