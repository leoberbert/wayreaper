//! Compositor-independent window model. Absent data stays `None`; nothing is invented.

use std::fmt;

use serde::{Serialize, Serializer};

/// Window identifier bound to the backend that issued it (`niri:19`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowId {
    pub backend: &'static str,
    pub raw: u64,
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
    pub focused: bool,
    pub floating: Option<bool>,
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
