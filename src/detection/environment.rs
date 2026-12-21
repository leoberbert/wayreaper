//! Session environment snapshot and compositor candidate inference.

use std::path::PathBuf;

use serde::Serialize;

use crate::backends::BackendKind;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Environment {
    pub session_type: Option<String>,
    pub current_desktop: Option<String>,
    pub session_desktop: Option<String>,
    pub desktop_session: Option<String>,
    pub wayland_display: Option<String>,
    pub display: Option<String>,
    pub xdg_runtime_dir: Option<PathBuf>,
    pub niri_socket: Option<PathBuf>,
    pub hyprland_instance: Option<String>,
    pub sway_socket: Option<PathBuf>,
}

impl Environment {
    pub fn from_process_env() -> Self {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let get = |key: &str| get(key).filter(|v| !v.is_empty());
        Self {
            session_type: get("XDG_SESSION_TYPE"),
            current_desktop: get("XDG_CURRENT_DESKTOP"),
            session_desktop: get("XDG_SESSION_DESKTOP"),
            desktop_session: get("DESKTOP_SESSION"),
            wayland_display: get("WAYLAND_DISPLAY"),
            display: get("DISPLAY"),
            xdg_runtime_dir: get("XDG_RUNTIME_DIR").map(PathBuf::from),
            niri_socket: get("NIRI_SOCKET").map(PathBuf::from),
            hyprland_instance: get("HYPRLAND_INSTANCE_SIGNATURE"),
            sway_socket: get("SWAYSOCK").map(PathBuf::from),
        }
    }

    pub fn is_wayland(&self) -> bool {
        self.session_type.as_deref() == Some("wayland") || self.wayland_display.is_some()
    }

    /// Compositors this environment points at, most specific evidence first.
    /// Candidates are hints only: a backend must still prove itself by connecting.
    pub fn candidates(&self) -> Vec<BackendKind> {
        let mut out = Vec::new();
        let mut push = |kind: BackendKind| {
            if !out.contains(&kind) {
                out.push(kind);
            }
        };

        // Compositor-specific IPC variables are the strongest hint.
        if self.niri_socket.is_some() {
            push(BackendKind::Niri);
        }
        if self.hyprland_instance.is_some() {
            push(BackendKind::Hyprland);
        }
        if self.sway_socket.is_some() {
            push(BackendKind::Sway);
        }

        for value in [
            &self.current_desktop,
            &self.session_desktop,
            &self.desktop_session,
        ]
        .into_iter()
        .flatten()
        {
            for token in value.split(':') {
                let kind = match token.trim().to_ascii_lowercase().as_str() {
                    "niri" => BackendKind::Niri,
                    "hyprland" => BackendKind::Hyprland,
                    "sway" => BackendKind::Sway,
                    "kde" | "plasma" => BackendKind::Kde,
                    "gnome" | "gnome-xorg" | "ubuntu" => BackendKind::Gnome,
                    "cosmic" => BackendKind::Cosmic,
                    _ => continue,
                };
                push(kind);
            }
        }

        // Native Wayland backends win; X11 is a candidate only as the session itself or fallback.
        if self.display.is_some() && !self.is_wayland() {
            push(BackendKind::X11);
        }
        out
    }
}
