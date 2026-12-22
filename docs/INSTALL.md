# Installing WayReaper

WayReaper is one self-contained binary named `wayreaper`. Pick one way to get it.

## Quick install

**Arch Linux and derivatives (AUR)**, built from the release source:

```bash
yay -S wayreaper        # or paru -S wayreaper
```

The package installs the binary, the logo as an icon, a menu entry and the GNOME Shell extension. The AUR search index can take a few minutes to list a new package.

**Release tarball** (x86_64 and aarch64, glibc 2.35 or newer), from the [releases page](https://github.com/leoberbert/wayreaper/releases):

```bash
tar -xzf wayreaper-0.1.0-x86_64-linux.tar.gz
install -Dm755 wayreaper-0.1.0-x86_64-linux/wayreaper ~/.local/bin/wayreaper
```

Check the download with the `.sha256` file next to it. The tarball also has the icons and a menu entry under `share/`.

**Flatpak** (`wayreaper-0.1.0.flatpak` on the same page) is a reduced edition that can only ask a window to close; read [FLATPAK.md](FLATPAK.md) first.

The rest of this page builds from source.

## 1. Requirements

- Linux with a Wayland session. Backends exist for **Niri**, **KDE Plasma**, **GNOME** (needs a small Shell extension, see [GNOME.md](GNOME.md)), **Hyprland**, **Sway** and **COSMIC**; see [COMPATIBILITY.md](COMPATIBILITY.md).
- Rust (stable) and Git.

Install Rust with your distribution or with rustup:

```bash
# Arch / Manjaro / BigLinux
sudo pacman -S --needed rust git
# Fedora
sudo dnf install rust cargo git
# Debian / Ubuntu
sudo apt install cargo git
# any distro, official installer
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

## 2. Build

```bash
git clone https://github.com/leoberbert/wayreaper
cd wayreaper
cargo build --release
```

The binary is `target/release/wayreaper`. Try it before installing:

```bash
./target/release/wayreaper --doctor
```

It should print `backend operational`. If it does not, read the BACKENDS section of the output.

## 3. Put it in your PATH

Pick **one** option.

### Option A: your user only (recommended, no sudo)

```bash
install -Dm755 target/release/wayreaper ~/.local/bin/wayreaper
```

`~/.local/bin` must be in your `PATH`. Check:

```bash
echo "$PATH" | tr ':' '\n' | grep -x "$HOME/.local/bin"
```

If nothing is printed, add it and open a new terminal:

```bash
# bash
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc
# zsh
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.zshrc
# fish
fish_add_path ~/.local/bin
```

### Option B: all users, `/usr/local/bin`

```bash
sudo install -Dm755 target/release/wayreaper /usr/local/bin/wayreaper
```

`/usr/local/bin` is in the default `PATH` on practically every distribution. This is the right place for software you built yourself.

### Option C: with Cargo

```bash
cargo install --path .
```

This installs to `~/.cargo/bin`, which must be in your `PATH` (rustup adds it for you).

### Not `/usr/bin`

`/usr/bin` belongs to your package manager. Files copied there are not tracked and can be overwritten or left behind by updates. Use A or B. If you still want it, `sudo install -Dm755 target/release/wayreaper /usr/bin/wayreaper` works, but you must remove it by hand.

## 4. Verify

```bash
command -v wayreaper        # shows where it was found
wayreaper --version
wayreaper --doctor
wayreaper --dry-run         # click a window: nothing is sent
```

Then try it for real on a disposable window, such as a new terminal:

```bash
wayreaper --timeout 3       # click it: SIGTERM, waits up to 3 s for the exit
```

## 5. Bind it to a key

The bindings below use `--notify`: a shortcut has no terminal, so the result is shown as a desktop notification instead. It needs a notification service such as mako, dunst, swaync, or the one built into GNOME and KDE.

Binding is done in your compositor.

**Niri** (`~/.config/niri/config.kdl`):

```kdl
binds {
    Mod+Shift+K { spawn "wayreaper" "--notify"; }
}
```

**KDE Plasma**: System Settings, Keyboard, Shortcuts, Add New, Command or Script, enter `wayreaper`, then assign a key. Plasma may start commands without your shell `PATH`; if so, use the full path (`/home/you/.local/bin/wayreaper`).

**Hyprland** (0.55+ Lua config, `~/.config/hypr/hyprland.lua`):

```lua
hl.bind("SUPER + SHIFT + K", hl.dsp.exec_cmd("wayreaper --notify"))
```

On older, `hyprland.conf` based versions: `bind = SUPER SHIFT, K, exec, wayreaper --notify`. Both forms come from Hyprland's documentation and were not exercised here.

**Sway** (`~/.config/sway/config`): `bindsym $mod+Shift+k exec wayreaper --notify`. Reload with `swaymsg reload`. This is Sway's standard syntax; it was not exercised here.

**COSMIC**: Settings, Keyboard, Keyboard Shortcuts, Custom, add the command `wayreaper --graceful --notify`. COSMIC reports no PID, so without `--graceful` the command fails after you click. This was not exercised as a shortcut here.

Compositors without a backend cannot be used yet.

## Optional: menu entry and icon

The icon is the logo from the README. To get a "WayReaper" launcher in your application menu (it runs `wayreaper --notify`, so the result appears as a notification):

```bash
install -Dm644 packaging/wayreaper.desktop -t ~/.local/share/applications
cp -r assets/icons/hicolor ~/.local/share/icons/
```

The release tarball carries the same files under `share/`. Menus may start commands without your shell `PATH`; if the launcher does nothing, put the full path of `wayreaper` in the `Exec=` line.

## 6. Update and uninstall

```bash
git pull && cargo build --release
install -Dm755 target/release/wayreaper ~/.local/bin/wayreaper   # or the path you chose
```

```bash
rm ~/.local/bin/wayreaper          # option A
sudo rm /usr/local/bin/wayreaper   # option B
cargo uninstall wayreaper          # option C
```

## Troubleshooting

| Symptom | Cause and fix |
| --- | --- |
| `command not found` | The directory is not in `PATH`. See option A and open a new terminal. |
| `no usable compositor backend` | Run `wayreaper --doctor`. Your compositor may not be implemented yet. |
| `Connection refused` / D-Bus error on KDE | You are not inside the graphical session (for example over SSH). Export `DBUS_SESSION_BUS_ADDRESS`, `XDG_RUNTIME_DIR`, `WAYLAND_DISPLAY` and `XDG_CURRENT_DESKTOP=KDE`. |
| `selection cancelled` immediately | The compositor cancelled the pick. Click inside the session once and retry. |
| Exit code 5 | A safety check refused the target (compositor, its ancestors, another user's process). |
