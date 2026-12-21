//! GNOME Shell backend through the optional `wayreaper@leoberbert.github.io` extension.
//!
//! GNOME has no public API to list windows with PIDs, pick one with the mouse or close
//! one by id (`org.gnome.Shell.Introspect` is access-restricted and `Eval` is disabled), so
//! the extension in `integrations/gnome/` provides those three operations on the session bus
//! as `org.wayreaper.Shell1`. Process-level actions use the shared pidfd path.

use serde::Deserialize;
use zbus::blocking::{Connection, Proxy};

use crate::backends::WindowBackend;
use crate::core::capabilities::{BackendCapabilities, Support};
use crate::core::window::{ClientKind, Position, Size, WindowId, WindowInfo};
use crate::error::{Error, Result};

const NAME: &str = "gnome";
const BUS: &str = "org.wayreaper.Shell";
const PATH: &str = "/org/wayreaper/Shell";
const IFACE: &str = "org.wayreaper.Shell1";
const CANCELLED: &str = "org.wayreaper.Error.Cancelled";

const INSTALL_HINT: &str = "the WayReaper GNOME Shell extension is not running; \
install integrations/gnome/wayreaper@leoberbert.github.io, enable it and log in again \
(see docs/GNOME.md)";

pub struct GnomeBackend {
    conn: Connection,
}

/// One window as sent by the extension.
#[derive(Debug, Deserialize)]
pub struct ShellWindow {
    id: u64,
    pid: Option<i64>,
    app_id: Option<String>,
    title: Option<String>,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    focused: bool,
    workspace: Option<u32>,
    monitor: Option<i32>,
    client: String,
}

impl ShellWindow {
    pub fn into_info(self) -> WindowInfo {
        WindowInfo {
            id: WindowId {
                backend: NAME,
                raw: self.id.to_string(),
            },
            backend: NAME,
            app_id: self.app_id.filter(|s| !s.is_empty()),
            title: self.title.filter(|s| !s.is_empty()),
            pid: self
                .pid
                .and_then(|p| u32::try_from(p).ok())
                .filter(|p| *p > 0),
            workspace: self.workspace.map(|w| (w + 1).to_string()),
            monitor: self.monitor.filter(|m| *m >= 0).map(|m| m.to_string()),
            size: Some(Size {
                width: self.width,
                height: self.height,
            }),
            position: Some(Position {
                x: self.x,
                y: self.y,
            }),
            focused: Some(self.focused),
            floating: None,
            client: match self.client.as_str() {
                "wayland" => Some(ClientKind::Wayland),
                "x11" => Some(ClientKind::X11),
                _ => None,
            },
        }
    }
}

pub fn parse_window(json: &str) -> Result<WindowInfo> {
    serde_json::from_str::<ShellWindow>(json)
        .map(ShellWindow::into_info)
        .map_err(|e| comm(format!("invalid window from extension: {e}")))
}

pub fn parse_windows(json: &str) -> Result<Vec<WindowInfo>> {
    serde_json::from_str::<Vec<ShellWindow>>(json)
        .map(|v| v.into_iter().map(ShellWindow::into_info).collect())
        .map_err(|e| comm(format!("invalid window list from extension: {e}")))
}

impl GnomeBackend {
    /// Connect to the session bus and verify the extension is present.
    pub fn connect() -> Result<Self> {
        let conn = Connection::session()
            .map_err(|e| Error::BackendUnavailable(format!("cannot reach the session bus: {e}")))?;
        let backend = Self { conn };
        backend
            .shell()?
            .get_property::<String>("Version")
            .map_err(|e| match e {
                zbus::Error::MethodError(..) | zbus::Error::FDO(_) => {
                    Error::BackendUnavailable(INSTALL_HINT.into())
                }
                other => Error::BackendUnavailable(format!("{INSTALL_HINT} ({other})")),
            })?;
        Ok(backend)
    }

    fn shell(&self) -> Result<Proxy<'static>> {
        Proxy::new(&self.conn, BUS, PATH, IFACE).map_err(comm)
    }
}

fn comm(e: impl std::fmt::Display) -> Error {
    Error::Communication {
        backend: NAME,
        message: e.to_string(),
    }
}

impl WindowBackend for GnomeBackend {
    fn name(&self) -> &'static str {
        NAME
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            list_windows: Support::Supported,
            focused_window: Support::Supported,
            interactive_select: Support::Supported,
            process_id: Support::Partial("XWayland PIDs are claimed by the X client"),
            geometry: Support::Supported,
            graceful_close: Support::Supported,
            disconnect_client: Support::Supported,
            visual_highlight: Support::Supported,
            custom_cursor: Support::Supported,
            cancel: Support::Supported,
            inspect: Support::Supported,
        }
    }

    fn compositor_version(&self) -> Option<String> {
        let shell = Proxy::new(
            &self.conn,
            "org.gnome.Shell",
            "/org/gnome/Shell",
            "org.gnome.Shell",
        )
        .ok()?;
        shell.get_property::<String>("ShellVersion").ok()
    }

    fn compositor_pid(&self) -> Result<Option<u32>> {
        let bus = Proxy::new(
            &self.conn,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
        )
        .map_err(comm)?;
        let pid: u32 = bus
            .call("GetConnectionUnixProcessID", &("org.gnome.Shell",))
            .map_err(comm)?;
        Ok(Some(pid))
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        let json: String = self.shell()?.call("ListWindows", &()).map_err(comm)?;
        parse_windows(&json)
    }

    fn focused_window(&self) -> Result<Option<WindowInfo>> {
        Ok(self
            .list_windows()?
            .into_iter()
            .find(|w| w.focused == Some(true)))
    }

    fn pick_window(&self) -> Result<Option<WindowInfo>> {
        match self.shell()?.call::<_, _, String>("Pick", &()) {
            Ok(json) => parse_window(&json).map(Some),
            Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == CANCELLED => Ok(None),
            Err(e) => Err(comm(e)),
        }
    }

    fn close_window(&self, window: &WindowInfo) -> Result<()> {
        let id: u64 = window
            .id
            .raw
            .parse()
            .map_err(|_| comm(format!("`{}` is not a gnome window id", window.id)))?;
        self.shell()?
            .call::<_, _, ()>("Close", &(id,))
            .map_err(comm)
    }

    fn disconnect_client(&self, window: &WindowInfo) -> Result<()> {
        let id: u64 = window
            .id
            .raw
            .parse()
            .map_err(|_| comm(format!("`{}` is not a gnome window id", window.id)))?;
        self.shell()?.call::<_, _, ()>("Kill", &(id,)).map_err(comm)
    }

    fn window(&self, id: &WindowId) -> Result<Option<WindowInfo>> {
        let raw: u64 = id
            .raw
            .parse()
            .map_err(|_| comm(format!("`{id}` is not a gnome window id")))?;
        let json: String = self.shell()?.call("GetWindow", &(raw,)).map_err(comm)?;
        if json.is_empty() {
            Ok(None)
        } else {
            parse_window(&json).map(Some)
        }
    }
}
