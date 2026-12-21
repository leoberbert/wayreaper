//! Hyprland backend over its IPC command socket
//! (`$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock`).
//!
//! Hyprland has no request that only *picks* a window (`hyprctl kill` picks and kills in one
//! step), so the click is done by [`crate::overlay`] and mapped to a window with the
//! geometry Hyprland reports. Closing uses a dispatcher; since 0.55 dispatchers are Lua
//! expressions, before that they were `name args` strings.

use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use rustix::net::sockopt::socket_peercred;
use serde::Deserialize;

use crate::backends::WindowBackend;
use crate::core::capabilities::{BackendCapabilities, Support};
use crate::core::window::{ClientKind, Position, Size, WindowId, WindowInfo};
use crate::error::{Error, Result};
use crate::overlay::{self, OutputOrigin, Pick, Rect};

const NAME: &str = "hyprland";

#[derive(Debug, Deserialize, Clone)]
pub struct WorkspaceRef {
    id: i64,
    name: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct HyprWindow {
    address: String,
    #[serde(default)]
    mapped: bool,
    #[serde(default)]
    hidden: bool,
    at: [i32; 2],
    size: [i32; 2],
    workspace: WorkspaceRef,
    #[serde(default)]
    floating: bool,
    monitor: i64,
    #[serde(default)]
    class: String,
    #[serde(default, rename = "initialClass")]
    initial_class: String,
    #[serde(default)]
    title: String,
    pid: i64,
    #[serde(default)]
    xwayland: bool,
    #[serde(default, rename = "focusHistoryID")]
    focus_history_id: i64,
}

#[derive(Debug, Deserialize, Clone)]
pub struct HyprMonitor {
    id: i64,
    name: String,
    x: i32,
    y: i32,
    #[serde(rename = "activeWorkspace")]
    active_workspace: WorkspaceRef,
    #[serde(default, rename = "specialWorkspace")]
    special_workspace: Option<WorkspaceRef>,
}

#[derive(Debug, Deserialize)]
struct VersionInfo {
    version: String,
}

/// `major.minor` of a Hyprland version string such as `0.56.2`.
pub fn parse_version(v: &str) -> Option<(u32, u32)> {
    let mut parts = v.trim_start_matches('v').split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// 0.55 replaced string dispatchers with Lua expressions.
pub fn uses_lua_dispatchers(version: (u32, u32)) -> bool {
    version >= (0, 55)
}

/// Addresses are pointers in hex. Anything else must never reach a dispatcher string.
pub fn valid_address(address: &str) -> bool {
    address.len() > 2
        && address.len() <= 20
        && address.starts_with("0x")
        && address[2..].chars().all(|c| c.is_ascii_hexdigit())
}

pub struct HyprlandBackend {
    socket: PathBuf,
    version: (u32, u32),
    version_text: String,
}

impl HyprlandBackend {
    pub fn socket_path(runtime_dir: &std::path::Path, signature: &str) -> PathBuf {
        runtime_dir
            .join("hypr")
            .join(signature)
            .join(".socket.sock")
    }

    /// Connect and verify the socket answers like Hyprland.
    pub fn connect(socket: impl Into<PathBuf>) -> Result<Self> {
        let mut backend = Self {
            socket: socket.into(),
            version: (0, 0),
            version_text: String::new(),
        };
        let info: VersionInfo = backend.json("j/version")?;
        backend.version = parse_version(&info.version)
            .ok_or_else(|| comm(format!("unrecognised Hyprland version `{}`", info.version)))?;
        backend.version_text = info.version;
        Ok(backend)
    }

    fn raw(&self, request: &str) -> Result<String> {
        let mut stream = UnixStream::connect(&self.socket)
            .map_err(|e| comm(format!("cannot connect to {}: {e}", self.socket.display())))?;
        stream.write_all(request.as_bytes()).map_err(comm)?;
        stream.shutdown(Shutdown::Write).map_err(comm)?;
        let mut reply = String::new();
        stream.read_to_string(&mut reply).map_err(comm)?;
        Ok(reply)
    }

    fn json<T: for<'de> Deserialize<'de>>(&self, request: &str) -> Result<T> {
        let reply = self.raw(request)?;
        serde_json::from_str(&reply).map_err(|e| {
            comm(format!(
                "invalid reply to `{request}` ({e}): {}",
                reply.trim()
            ))
        })
    }

    fn dispatch(&self, lua: &str, legacy: &str) -> Result<()> {
        let request = if uses_lua_dispatchers(self.version) {
            format!("dispatch {lua}")
        } else {
            format!("dispatch {legacy}")
        };
        let reply = self.raw(&request)?;
        if reply.trim() == "ok" {
            Ok(())
        } else {
            Err(comm(format!(
                "Hyprland rejected the dispatch: {}",
                reply.trim()
            )))
        }
    }

    fn monitors(&self) -> Result<Vec<HyprMonitor>> {
        self.json("j/monitors")
    }

    fn clients(&self) -> Result<Vec<HyprWindow>> {
        self.json("j/clients")
    }

    fn active_address(&self) -> Result<Option<String>> {
        // `{}` when nothing is focused.
        #[derive(Deserialize)]
        struct Active {
            address: Option<String>,
        }
        Ok(self.json::<Active>("j/activewindow")?.address)
    }

    fn convert(
        &self,
        windows: Vec<HyprWindow>,
        monitors: &[HyprMonitor],
        active: Option<&str>,
    ) -> Vec<WindowInfo> {
        windows
            .into_iter()
            .filter(|w| w.mapped && !w.hidden)
            .map(|w| to_info(w, monitors, active))
            .collect()
    }
}

fn comm(e: impl std::fmt::Display) -> Error {
    Error::Communication {
        backend: NAME,
        message: e.to_string(),
    }
}

fn to_info(w: HyprWindow, monitors: &[HyprMonitor], active: Option<&str>) -> WindowInfo {
    let monitor = monitors.iter().find(|m| m.id == w.monitor);
    WindowInfo {
        id: WindowId {
            backend: NAME,
            raw: w.address.clone(),
        },
        backend: NAME,
        app_id: Some(w.class.clone())
            .filter(|c| !c.is_empty())
            .or_else(|| Some(w.initial_class.clone()).filter(|c| !c.is_empty())),
        title: Some(w.title).filter(|t| !t.is_empty()),
        pid: u32::try_from(w.pid).ok().filter(|p| *p > 0),
        workspace: Some(w.workspace.name).filter(|n| !n.is_empty()),
        monitor: monitor.map(|m| m.name.clone()),
        size: (w.size[0] >= 0 && w.size[1] >= 0).then(|| Size {
            width: w.size[0] as u32,
            height: w.size[1] as u32,
        }),
        position: Some(Position {
            x: w.at[0],
            y: w.at[1],
        }),
        focused: Some(active == Some(w.address.as_str())),
        floating: Some(w.floating),
        client: Some(if w.xwayland {
            ClientKind::X11
        } else {
            ClientKind::Wayland
        }),
    }
}

/// A window that can be clicked right now, in stacking-priority order.
#[derive(Debug, Clone)]
pub struct Clickable {
    pub address: String,
    pub rect: Rect,
}

/// Visible windows ordered topmost first. Hyprland reports no z-order, so floating windows
/// come before tiled ones and, within each group, the most recently focused come first.
pub fn clickable(windows: &[HyprWindow], monitors: &[HyprMonitor]) -> Vec<Clickable> {
    let mut shown: Vec<&HyprWindow> = windows
        .iter()
        .filter(|w| w.mapped && !w.hidden)
        .filter(|w| {
            monitors.iter().any(|m| {
                m.id == w.monitor
                    && (m.active_workspace.id == w.workspace.id
                        || m.special_workspace
                            .as_ref()
                            .is_some_and(|s| s.id == w.workspace.id))
            })
        })
        .collect();
    shown.sort_by_key(|w| (!w.floating, w.focus_history_id));
    shown
        .into_iter()
        .map(|w| Clickable {
            address: w.address.clone(),
            rect: Rect {
                x: w.at[0],
                y: w.at[1],
                width: w.size[0],
                height: w.size[1],
            },
        })
        .collect()
}

/// First (topmost) window containing the point.
pub fn hit(windows: &[Clickable], x: i32, y: i32) -> Option<&Clickable> {
    windows.iter().find(|w| w.rect.contains(x, y))
}

impl WindowBackend for HyprlandBackend {
    fn name(&self) -> &'static str {
        NAME
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            list_windows: Support::Supported,
            focused_window: Support::Supported,
            interactive_select: Support::Partial(
                "drawn by wayreaper with wlr-layer-shell; stacking order is inferred",
            ),
            process_id: Support::Supported,
            geometry: Support::Supported,
            graceful_close: Support::Supported,
            disconnect_client: if uses_lua_dispatchers(self.version) {
                Support::Supported
            } else {
                Support::NotSupportedByCompositor
            },
            visual_highlight: Support::Supported,
            custom_cursor: Support::Supported,
            cancel: Support::Supported,
            inspect: Support::Supported,
        }
    }

    fn compositor_version(&self) -> Option<String> {
        Some(self.version_text.clone())
    }

    fn compositor_pid(&self) -> Result<Option<u32>> {
        let stream = UnixStream::connect(&self.socket).map_err(comm)?;
        let cred = socket_peercred(&stream).map_err(|e| comm(format!("SO_PEERCRED: {e}")))?;
        Ok(Some(cred.pid.as_raw_nonzero().get() as u32))
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        let monitors = self.monitors()?;
        let active = self.active_address()?;
        Ok(self.convert(self.clients()?, &monitors, active.as_deref()))
    }

    fn focused_window(&self) -> Result<Option<WindowInfo>> {
        let Some(address) = self.active_address()? else {
            return Ok(None);
        };
        let monitors = self.monitors()?;
        Ok(self
            .convert(self.clients()?, &monitors, Some(&address))
            .into_iter()
            .find(|w| w.id.raw == address))
    }

    fn pick_window(&self) -> Result<Option<WindowInfo>> {
        let monitors = self.monitors()?;
        let windows = self.clients()?;
        let candidates = clickable(&windows, &monitors);
        let origins: Vec<OutputOrigin> = monitors
            .iter()
            .map(|m| OutputOrigin {
                name: m.name.clone(),
                x: m.x,
                y: m.y,
            })
            .collect();
        let for_hover = candidates.clone();
        let pick =
            overlay::pick_point(&origins, move |x, y| hit(&for_hover, x, y).map(|w| w.rect))?;
        let Pick::Clicked { x, y } = pick else {
            return Ok(None);
        };
        let Some(target) = hit(&candidates, x, y) else {
            return Ok(None);
        };
        // Re-read: the window list may have changed while the user was choosing.
        let active = self.active_address()?;
        let monitors = self.monitors()?;
        Ok(self
            .convert(self.clients()?, &monitors, active.as_deref())
            .into_iter()
            .find(|w| w.id.raw == target.address))
    }

    fn close_window(&self, window: &WindowInfo) -> Result<()> {
        let address = checked_address(window)?;
        self.dispatch(
            &format!("hl.dsp.window.close({{ window = \"address:{address}\" }})"),
            &format!("closewindow address:{address}"),
        )
    }

    fn disconnect_client(&self, window: &WindowInfo) -> Result<()> {
        if !uses_lua_dispatchers(self.version) {
            return Err(Error::Unsupported(
                "Hyprland older than 0.55 has no window kill dispatcher by address".into(),
            ));
        }
        let address = checked_address(window)?;
        self.dispatch(
            &format!("hl.dsp.window.kill({{ window = \"address:{address}\" }})"),
            "",
        )
    }
}

fn checked_address(window: &WindowInfo) -> Result<&str> {
    if valid_address(&window.id.raw) {
        Ok(&window.id.raw)
    } else {
        Err(comm(format!(
            "`{}` is not a hyprland window address",
            window.id
        )))
    }
}
