//! Compositor backends.

mod backend;
pub mod cosmic;
pub mod gnome;
pub mod hyprland;
pub mod kde;
pub mod niri;
pub mod sway;

use clap::ValueEnum;
use serde::Serialize;

pub use backend::WindowBackend;

/// Every compositor wayreaper knows about, implemented or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum BackendKind {
    Niri,
    Hyprland,
    Sway,
    Kde,
    Gnome,
    Cosmic,
    X11,
}

impl BackendKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BackendKind::Niri => "niri",
            BackendKind::Hyprland => "hyprland",
            BackendKind::Sway => "sway",
            BackendKind::Kde => "kde",
            BackendKind::Gnome => "gnome",
            BackendKind::Cosmic => "cosmic",
            BackendKind::X11 => "x11",
        }
    }

    pub fn is_implemented(self) -> bool {
        matches!(
            self,
            BackendKind::Niri
                | BackendKind::Kde
                | BackendKind::Gnome
                | BackendKind::Hyprland
                | BackendKind::Sway
                | BackendKind::Cosmic
        )
    }
}
