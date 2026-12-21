//! Compositor-independent window model. Absent data stays `None`; nothing is invented.

use std::fmt;

use serde::{Serialize, Serializer};

/// Window identifier bound to the backend that issued it (`niri:19`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowId {
    pub backend: &'static str,
    /// Backend-specific identifier (a number on Niri, a UUID on KDE).
    pub raw: String,
}

impl fmt::Display for WindowId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.backend, self.raw)
    }
}

impl Serialize for WindowId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

/// How the window's client talks to the compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientKind {
    Wayland,
    /// XWayland: the PID may be claimed by the X client rather than verified.
    X11,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WindowInfo {
    pub id: WindowId,
    pub backend: &'static str,
    pub app_id: Option<String>,
    pub title: Option<String>,
    /// PID as reported by the compositor (taken from the client socket credentials, not
    /// from the client itself, on compositors that do so).
    pub pid: Option<u32>,
    pub workspace: Option<String>,
    pub monitor: Option<String>,
    pub size: Option<Size>,
    pub position: Option<Position>,
    /// `None` when the backend cannot tell.
    pub focused: Option<bool>,
    pub floating: Option<bool>,
    pub client: Option<ClientKind>,
}

impl WindowInfo {
    /// Short human label: app id, falling back to the title.
    pub fn label(&self) -> &str {
        self.app_id
            .as_deref()
            .or(self.title.as_deref())
            .unwrap_or("<unknown>")
    }
}
