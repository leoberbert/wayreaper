# Flatpak

The Flatpak is a **reduced edition**. Use the native package or the release tarball when you can.

## What the sandbox takes away

- **No SIGTERM, no `--force`, no `--disconnect`.** A Flatpak sandbox has its own PID namespace. The PIDs a compositor reports belong to the host, so `/proc/<pid>` inside the sandbox is a different process or none, and checking or signalling it would act on the wrong one. wayreaper detects the sandbox (`/.flatpak-info`), refuses every PID-based operation with exit 4 and `--doctor` prints `Sandbox: Flatpak`. Only `--graceful` (a close request through the compositor) works. This is the main limit and it cannot be lifted without leaving the sandbox.
- **KDE Plasma is not supported.** The KDE backend loads a script file from `$XDG_RUNTIME_DIR` into KWin, and KWin cannot read files that live inside the sandbox.
- **Niri and Sway need a per-session override.** Their IPC sockets are files directly in `$XDG_RUNTIME_DIR` (`niri.wayland-1.<pid>.sock`), which a manifest cannot grant narrowly. Name the socket when you run it:

  ```bash
  flatpak run --filesystem="$NIRI_SOCKET" io.github.leoberbert.wayreaper --doctor
  flatpak run --filesystem="$SWAYSOCK"    io.github.leoberbert.wayreaper --doctor
  ```

  To make the menu entry work too, grant the socket as a user override instead:

  ```bash
  flatpak override --user --filesystem="$NIRI_SOCKET" io.github.leoberbert.wayreaper
  ```

  The file name changes at every login, so the override has to be redone each time. Without it the menu entry shows a notification "no usable backend", and the message names the exact `flatpak override` command to run. `flatpak override --user --reset io.github.leoberbert.wayreaper` removes it.

## What it grants

`--socket=wayland` (the click overlay and COSMIC's protocols), `--talk-name=org.freedesktop.Notifications` (`--notify`), `--talk-name=org.wayreaper.Shell` (the GNOME extension) and `--filesystem=xdg-run/hypr` (Hyprland's sockets). Nothing else: no home directory, no network, no `/dev`.

## Build and install

```bash
flatpak install --user flathub org.freedesktop.Platform//26.08 org.freedesktop.Sdk//26.08 \
  org.freedesktop.Sdk.Extension.rust-stable//26.08
cd packaging/flatpak
flatpak-builder --user --force-clean --install build io.github.leoberbert.wayreaper.yml
flatpak run io.github.leoberbert.wayreaper --doctor
```

The build is offline: every crate is listed with its checksum in `packaging/flatpak/cargo-sources.json`. After changing `Cargo.lock`, regenerate it with `scripts/flatpak-sources.sh`.

## Evidence

Built and run on Niri 26.04 (CachyOS), 2026-12-21, as described in [COMPATIBILITY.md](COMPATIBILITY.md#flatpak). COSMIC, GNOME and Hyprland inside the sandbox have **not** been exercised. Flathub submission is not done and not promised: its reviewers may object to the limits above.
