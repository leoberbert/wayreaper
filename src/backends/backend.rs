use crate::core::capabilities::BackendCapabilities;
use crate::core::window::{WindowId, WindowInfo};
use crate::error::Result;

/// Contract every compositor backend implements. A backend implements only what its
/// compositor really offers and reports the rest through [`BackendCapabilities`];
/// unsupported operations return explicit errors and are never replaced by another action.
pub trait WindowBackend {
    fn name(&self) -> &'static str;

    fn capabilities(&self) -> BackendCapabilities;

    /// Compositor version string, when it can be queried.
    fn compositor_version(&self) -> Option<String>;

    /// PID of the compositor, used to protect it from process-level actions.
    fn compositor_pid(&self) -> Result<Option<u32>>;

    fn list_windows(&self) -> Result<Vec<WindowInfo>>;

    /// `None` when no window has focus.
    fn focused_window(&self) -> Result<Option<WindowInfo>>;

    /// Let the user pick a window interactively. `None` means the user cancelled.
    fn pick_window(&self) -> Result<Option<WindowInfo>>;

    /// Ask the compositor to close the window (the application may still refuse or prompt).
    fn close_window(&self, window: &WindowInfo) -> Result<()>;

    /// Disconnect the window's client the way `xkill` does, using the compositor's own
    /// mechanism. Only backends declaring `disconnect_client` support implement it.
    fn disconnect_client(&self, window: &WindowInfo) -> Result<()>;

    /// Current state of a window, `None` if it no longer exists.
    fn window(&self, id: &WindowId) -> Result<Option<WindowInfo>> {
        Ok(self.list_windows()?.into_iter().find(|w| &w.id == id))
    }
}
