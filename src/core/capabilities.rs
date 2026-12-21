//! Capability model. Distinguishes "the compositor cannot" from "wayreaper does not (yet)".

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "status", content = "detail", rename_all = "snake_case")]
pub enum Support {
    Supported,
    /// Works with a documented restriction.
    Partial(&'static str),
    /// The compositor exposes no mechanism for it.
    NotSupportedByCompositor,
    /// The compositor could support it, wayreaper has no implementation.
    NotImplemented,
}

impl Support {
    pub fn is_usable(self) -> bool {
        matches!(self, Support::Supported | Support::Partial(_))
    }

    pub fn label(self) -> String {
        match self {
            Support::Supported => "supported".into(),
            Support::Partial(why) => format!("partial ({why})"),
            Support::NotSupportedByCompositor => "not supported by compositor".into(),
            Support::NotImplemented => "not implemented".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackendCapabilities {
    pub list_windows: Support,
    pub focused_window: Support,
    pub interactive_select: Support,
    pub process_id: Support,
    pub geometry: Support,
    pub graceful_close: Support,
    pub disconnect_client: Support,
    pub visual_highlight: Support,
    pub custom_cursor: Support,
    pub cancel: Support,
    pub inspect: Support,
}

impl BackendCapabilities {
    /// `(label, support)` rows in display order.
    pub fn rows(&self) -> [(&'static str, Support); 11] {
        [
            ("List windows", self.list_windows),
            ("Focused window", self.focused_window),
            ("Interactive select", self.interactive_select),
            ("Process id", self.process_id),
            ("Geometry", self.geometry),
            ("Graceful close", self.graceful_close),
            ("Disconnect client", self.disconnect_client),
            ("Visual highlight", self.visual_highlight),
            ("Custom cursor", self.custom_cursor),
            ("Cancel", self.cancel),
            ("Inspect", self.inspect),
        ]
    }
}
