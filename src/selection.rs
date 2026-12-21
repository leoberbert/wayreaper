//! Resolves the window an operation targets. There is deliberately no fallback between
//! modes: if interactive picking is unavailable, the focused window is never used instead.

use crate::backends::WindowBackend;
use crate::core::window::WindowInfo;
use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Pick,
    Focused,
}

pub fn select(backend: &dyn WindowBackend, target: Target) -> Result<WindowInfo> {
    let caps = backend.capabilities();
    match target {
        Target::Pick => {
            if !caps.interactive_select.is_usable() {
                return Err(Error::Unsupported(format!(
                    "backend `{}` has no interactive window selection; \
                     use --focused or --list to choose a target explicitly",
                    backend.name()
                )));
            }
            backend.pick_window()?.ok_or(Error::Cancelled)
        }
        Target::Focused => {
            if !caps.focused_window.is_usable() {
                return Err(Error::Unsupported(format!(
                    "backend `{}` cannot report the focused window",
                    backend.name()
                )));
            }
            backend
                .focused_window()?
                .ok_or_else(|| Error::Target("no window is focused".into()))
        }
    }
}
