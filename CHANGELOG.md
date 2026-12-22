# Changelog

## Unreleased

- Initial implementation: CLI, detection, `--doctor`, Niri backend, safe process termination.
- Backends for KDE Plasma, GNOME (Shell extension), Hyprland and Sway; layer-shell click picker.
- `--disconnect` where the compositor can end a client itself.
- `--notify`: show the result or error as a desktop notification.
- COSMIC backend (list, focused, click-to-pick, graceful close). COSMIC reports no PID, so terminate and kill are refused.
