//! KDE Plasma backend over KWin's D-Bus interface (`org.kde.KWin` at `/KWin`).
//!
//! KWin offers a native interactive pick (`queryWindowInfo`) that returns the clicked
//! window's PID, UUID and geometry, and `getWindowInfo(uuid)` to re-check a window.
//! It has no method to list windows or close one by id without loading a KWin script, so
//! those capabilities are reported as not implemented. Process-level actions work through
//! the shared pidfd path.

use std::collections::HashMap;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::OwnedValue;

use crate::backends::WindowBackend;
use crate::core::capabilities::{BackendCapabilities, Support};
use crate::core::window::{Position, Size, WindowId, WindowInfo};
use crate::error::{Error, Result};

const NAME: &str = "kde";
const KWIN_BUS: &str = "org.kde.KWin";
const USER_CANCEL: &str = "org.kde.KWin.Error.UserCancel";

/// Property map returned by `queryWindowInfo` / `getWindowInfo`.
pub type InfoMap = HashMap<String, OwnedValue>;

pub struct KdeBackend {
    conn: Connection,
}

impl KdeBackend {
    /// Connect to the session bus and verify that KWin answers.
    pub fn connect() -> Result<Self> {
        let conn = Connection::session()
            .map_err(|e| Error::BackendUnavailable(format!("cannot reach the session bus: {e}")))?;
        let backend = Self { conn };
        backend
            .kwin()?
            .call::<_, _, String>("activeOutputName", &())
            .map_err(|e| Error::BackendUnavailable(format!("org.kde.KWin did not answer: {e}")))?;
        Ok(backend)
    }

    fn kwin(&self) -> Result<Proxy<'static>> {
        Proxy::new(&self.conn, KWIN_BUS, "/KWin", "org.kde.KWin").map_err(comm)
    }
}

fn comm(e: impl std::fmt::Display) -> Error {
    Error::Communication {
        backend: NAME,
        message: e.to_string(),
    }
}

fn get<T: TryFrom<OwnedValue>>(map: &InfoMap, key: &str) -> Option<T> {
    map.get(key)?
        .try_clone()
        .ok()
        .and_then(|v| T::try_from(v).ok())
}

/// KWin does not document the numeric D-Bus types of these fields, so accept any integer
/// or floating-point representation.
fn get_num(map: &InfoMap, key: &str) -> Option<i64> {
    let value = map.get(key)?;
    let clone = || value.try_clone().ok();
    if let Some(n) = clone().and_then(|v| i32::try_from(v).ok()) {
        return Some(n.into());
    }
    if let Some(n) = clone().and_then(|v| u32::try_from(v).ok()) {
        return Some(n.into());
    }
    if let Some(n) = clone().and_then(|v| i64::try_from(v).ok()) {
        return Some(n);
    }
    clone()
        .and_then(|v| f64::try_from(v).ok())
        .map(|f| f as i64)
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty())
}

/// Convert KWin's property map. `None` if it has no UUID (e.g. an unknown window).
pub fn window_from_info(map: &InfoMap) -> Option<WindowInfo> {
    let uuid: String = non_empty(get(map, "uuid"))?;
    let dim = |key| get_num(map, key).and_then(|v| u32::try_from(v).ok());
    Some(WindowInfo {
        id: WindowId {
            backend: NAME,
            raw: uuid,
        },
        backend: NAME,
        app_id: non_empty(get(map, "resourceClass")).or_else(|| non_empty(get(map, "desktopFile"))),
        title: non_empty(get(map, "caption")),
        pid: get_num(map, "pid")
            .and_then(|p| u32::try_from(p).ok())
            .filter(|p| *p > 0),
        workspace: None,
        monitor: None,
        size: dim("width")
            .zip(dim("height"))
            .map(|(width, height)| Size { width, height }),
        position: get_num(map, "x").zip(get_num(map, "y")).and_then(|(x, y)| {
            Some(Position {
                x: i32::try_from(x).ok()?,
                y: i32::try_from(y).ok()?,
            })
        }),
        focused: None,
        floating: None,
        client: None,
    })
}

fn unsupported(what: &str) -> Error {
    Error::Unsupported(format!(
        "the KDE backend cannot {what} yet (KWin needs a script for it, which is not implemented)"
    ))
}

impl WindowBackend for KdeBackend {
    fn name(&self) -> &'static str {
        NAME
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            list_windows: Support::NotImplemented,
            focused_window: Support::NotImplemented,
            interactive_select: Support::Supported,
            process_id: Support::Supported,
            geometry: Support::Supported,
            graceful_close: Support::NotImplemented,
            disconnect_client: Support::NotImplemented,
            visual_highlight: Support::NotImplemented,
            custom_cursor: Support::NotImplemented,
            cancel: Support::Supported,
            inspect: Support::Supported,
        }
    }

    fn compositor_version(&self) -> Option<String> {
        let info: String = self.kwin().ok()?.call("supportInformation", &()).ok()?;
        info.lines()
            .find_map(|l| l.strip_prefix("KWin version:"))
            .map(|v| v.trim().to_string())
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
            .call("GetConnectionUnixProcessID", &(KWIN_BUS,))
            .map_err(comm)?;
        Ok(Some(pid))
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        Err(unsupported("list windows"))
    }

    fn focused_window(&self) -> Result<Option<WindowInfo>> {
        Err(unsupported("report the focused window"))
    }

    fn pick_window(&self) -> Result<Option<WindowInfo>> {
        match self.kwin()?.call::<_, _, InfoMap>("queryWindowInfo", &()) {
            Ok(map) => window_from_info(&map)
                .map(Some)
                .ok_or_else(|| comm("KWin returned a window without a UUID")),
            Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == USER_CANCEL => Ok(None),
            Err(e) => Err(comm(e)),
        }
    }

    fn disconnect_client(&self, _window: &WindowInfo) -> Result<()> {
        Err(Error::Unsupported(
            "KWin can only disconnect a client interactively (killWindow), not by window id; use --force"
                .into(),
        ))
    }

    fn close_window(&self, _window: &WindowInfo) -> Result<()> {
        Err(unsupported("ask a window to close"))
    }

    fn window(&self, id: &WindowId) -> Result<Option<WindowInfo>> {
        let map: InfoMap = self
            .kwin()?
            .call("getWindowInfo", &(id.raw.as_str(),))
            .map_err(comm)?;
        Ok(window_from_info(&map))
    }
}
