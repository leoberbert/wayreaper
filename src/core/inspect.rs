use serde::Serialize;

use crate::core::process::ProcessInfo;
use crate::core::window::WindowInfo;

/// A window plus what `/proc` says about its owning process (when readable).
#[derive(Debug, Clone, Serialize)]
pub struct InspectReport {
    pub window: WindowInfo,
    pub process: Option<ProcessInfo>,
}

impl InspectReport {
    pub fn new(window: WindowInfo) -> Self {
        let process = window.pid.and_then(|pid| ProcessInfo::read(pid).ok());
        Self { window, process }
    }
}
