//! Sway backend over the i3-compatible IPC socket (`$SWAYSOCK`).
//!
//! Sway lists windows with PIDs (`GET_TREE`) and closes them with `[con_id=N] kill`, but has
//! no request that picks a window with the mouse (i3-compatible IPC). The click is done by [`crate::overlay`] and
//! mapped to a window with the geometry from the tree.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use rustix::net::sockopt::socket_peercred;
use serde::Deserialize;

use crate::backends::WindowBackend;
use crate::core::capabilities::{BackendCapabilities, Support};
use crate::core::window::{ClientKind, Position, Size, WindowId, WindowInfo};
use crate::error::{Error, Result};
use crate::overlay::{self, OutputOrigin, Pick, Rect};

const NAME: &str = "sway";
const MAGIC: &[u8; 6] = b"i3-ipc";
const RUN_COMMAND: u32 = 0;
const GET_OUTPUTS: u32 = 3;
const GET_TREE: u32 = 4;
const GET_VERSION: u32 = 7;
/// Replies larger than this are not Sway talking.
const MAX_REPLY: usize = 16 * 1024 * 1024;

#[derive(Debug, Deserialize)]
struct Node {
    id: u64,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    pid: Option<i64>,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    focused: bool,
    #[serde(default)]
    visible: Option<bool>,
    rect: SwayRect,
    #[serde(default)]
    window_properties: Option<WindowProperties>,
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    floating_nodes: Vec<Node>,
    /// Child ids, most recently focused first.
    #[serde(default)]
    focus: Vec<u64>,
}

#[derive(Debug, Deserialize, Clone, Copy)]
struct SwayRect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(Debug, Deserialize)]
struct WindowProperties {
    #[serde(default)]
    class: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OutputReply {
    name: String,
    rect: SwayRect,
}

#[derive(Debug, Deserialize)]
struct VersionReply {
    human_readable: String,
}

#[derive(Debug, Deserialize)]
struct CommandResult {
    success: bool,
    #[serde(default)]
    error: Option<String>,
}

/// A window found in the tree, with what is needed to order and show it.
#[derive(Debug, Clone)]
pub struct SwayWindow {
    pub info: WindowInfo,
    pub rect: Rect,
    pub floating: bool,
    pub visible: bool,
    /// Position in its parent's focus list; lower means more recently focused.
    pub rank: usize,
}

/// Every window in a `GET_TREE` reply.
pub fn windows_from_tree(json: &str) -> Result<Vec<SwayWindow>> {
    let root: Node =
        serde_json::from_str(json).map_err(|e| comm(format!("invalid tree from sway: {e}")))?;
    let mut out = Vec::new();
    collect(&root, None, None, 0, &mut out);
    Ok(out)
}

fn collect(
    node: &Node,
    output: Option<&str>,
    workspace: Option<&str>,
    rank: usize,
    out: &mut Vec<SwayWindow>,
) {
    let (mut output, mut workspace) = (output, workspace);
    match node.kind.as_str() {
        "output" => {
            // `__i3` holds the scratchpad workspace and is not a monitor.
            if node.name.as_deref() == Some("__i3") {
                output = None;
            } else {
                output = node.name.as_deref();
            }
        }
        "workspace" => workspace = node.name.as_deref(),
        _ => {}
    }

    let is_leaf = node.nodes.is_empty() && node.floating_nodes.is_empty();
    if matches!(node.kind.as_str(), "con" | "floating_con")
        && is_leaf
        && let Some(pid) = node.pid
    {
        out.push(SwayWindow {
            info: to_info(node, pid, output, workspace),
            rect: Rect {
                x: node.rect.x,
                y: node.rect.y,
                width: node.rect.width,
                height: node.rect.height,
            },
            floating: node.kind == "floating_con",
            visible: node.visible.unwrap_or(true),
            rank,
        });
    }

    for child in node.nodes.iter().chain(&node.floating_nodes) {
        let rank = node
            .focus
            .iter()
            .position(|id| *id == child.id)
            .unwrap_or(usize::MAX);
        collect(child, output, workspace, rank, out);
    }
}

fn to_info(node: &Node, pid: i64, output: Option<&str>, workspace: Option<&str>) -> WindowInfo {
    let class = node
        .window_properties
        .as_ref()
        .and_then(|p| p.class.clone())
        .filter(|c| !c.is_empty());
    let wayland = node.app_id.is_some();
    WindowInfo {
        id: WindowId {
            backend: NAME,
            raw: node.id.to_string(),
        },
        backend: NAME,
        app_id: node.app_id.clone().filter(|a| !a.is_empty()).or(class),
        title: node.name.clone().filter(|t| !t.is_empty()),
        pid: u32::try_from(pid).ok().filter(|p| *p > 0),
        workspace: workspace.map(str::to_string),
        monitor: output.map(str::to_string),
        size: (node.rect.width >= 0 && node.rect.height >= 0).then_some(Size {
            width: node.rect.width as u32,
            height: node.rect.height as u32,
        }),
        position: Some(Position {
            x: node.rect.x,
            y: node.rect.y,
        }),
        focused: Some(node.focused),
        floating: Some(node.kind == "floating_con"),
        client: Some(if wayland {
            ClientKind::Wayland
        } else {
            ClientKind::X11
        }),
    }
}

/// Visible windows, topmost first: floating before tiled, then most recently focused.
pub fn clickable(windows: &[SwayWindow]) -> Vec<(String, Rect)> {
    let mut shown: Vec<&SwayWindow> = windows.iter().filter(|w| w.visible).collect();
    shown.sort_by_key(|w| (!w.floating, w.rank));
    shown
        .into_iter()
        .map(|w| (w.info.id.raw.clone(), w.rect))
        .collect()
}

/// Topmost window containing the point.
pub fn hit(windows: &[(String, Rect)], x: i32, y: i32) -> Option<&(String, Rect)> {
    windows.iter().find(|(_, r)| r.contains(x, y))
}

pub struct SwayBackend {
    socket: PathBuf,
    version: String,
}

impl SwayBackend {
    /// Connect and verify the socket answers like Sway.
    pub fn connect(socket: impl Into<PathBuf>) -> Result<Self> {
        let mut backend = Self {
            socket: socket.into(),
            version: String::new(),
        };
        let reply: VersionReply = backend.json(GET_VERSION, "")?;
        backend.version = reply.human_readable;
        Ok(backend)
    }

    fn call(&self, message_type: u32, payload: &str) -> Result<String> {
        let mut stream = UnixStream::connect(&self.socket)
            .map_err(|e| comm(format!("cannot connect to {}: {e}", self.socket.display())))?;
        let mut message = Vec::with_capacity(14 + payload.len());
        message.extend_from_slice(MAGIC);
        message.extend_from_slice(&(payload.len() as u32).to_ne_bytes());
        message.extend_from_slice(&message_type.to_ne_bytes());
        message.extend_from_slice(payload.as_bytes());
        stream.write_all(&message).map_err(comm)?;

        let mut header = [0u8; 14];
        stream.read_exact(&mut header).map_err(comm)?;
        if &header[..6] != MAGIC {
            return Err(comm("the socket did not answer with the i3-ipc protocol"));
        }
        let len = u32::from_ne_bytes(header[6..10].try_into().expect("4 bytes")) as usize;
        if len > MAX_REPLY {
            return Err(comm(format!("implausible reply size {len}")));
        }
        let mut body = vec![0u8; len];
        stream.read_exact(&mut body).map_err(comm)?;
        String::from_utf8(body).map_err(|e| comm(format!("reply is not UTF-8: {e}")))
    }

    fn json<T: for<'de> Deserialize<'de>>(&self, message_type: u32, payload: &str) -> Result<T> {
        let reply = self.call(message_type, payload)?;
        serde_json::from_str(&reply).map_err(|e| {
            comm(format!(
                "invalid reply ({e}): {}",
                reply.chars().take(200).collect::<String>()
            ))
        })
    }

    fn tree(&self) -> Result<Vec<SwayWindow>> {
        windows_from_tree(&self.call(GET_TREE, "")?)
    }
}

fn comm(e: impl std::fmt::Display) -> Error {
    Error::Communication {
        backend: NAME,
        message: e.to_string(),
    }
}

impl WindowBackend for SwayBackend {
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
            process_id: Support::Partial("XWayland PIDs are claimed by the X client"),
            geometry: Support::Supported,
            graceful_close: Support::Supported,
            disconnect_client: Support::NotSupportedByCompositor,
            visual_highlight: Support::Supported,
            custom_cursor: Support::Supported,
            cancel: Support::Supported,
            inspect: Support::Supported,
        }
    }

    fn compositor_version(&self) -> Option<String> {
        Some(self.version.clone())
    }

    fn compositor_pid(&self) -> Result<Option<u32>> {
        let stream = UnixStream::connect(&self.socket).map_err(comm)?;
        let cred = socket_peercred(&stream).map_err(|e| comm(format!("SO_PEERCRED: {e}")))?;
        Ok(Some(cred.pid.as_raw_nonzero().get() as u32))
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        Ok(self.tree()?.into_iter().map(|w| w.info).collect())
    }

    fn focused_window(&self) -> Result<Option<WindowInfo>> {
        Ok(self
            .tree()?
            .into_iter()
            .map(|w| w.info)
            .find(|w| w.focused == Some(true)))
    }

    fn pick_window(&self) -> Result<Option<WindowInfo>> {
        let windows = self.tree()?;
        let candidates = clickable(&windows);
        let outputs: Vec<OutputReply> = self.json(GET_OUTPUTS, "")?;
        let origins: Vec<OutputOrigin> = outputs
            .iter()
            .map(|o| OutputOrigin {
                name: o.name.clone(),
                x: o.rect.x,
                y: o.rect.y,
            })
            .collect();

        let for_hover = candidates.clone();
        let pick = overlay::pick_point(&origins, move |x, y| hit(&for_hover, x, y).map(|w| w.1))?;
        let Pick::Clicked { x, y } = pick else {
            return Ok(None);
        };
        let Some((id, _)) = hit(&candidates, x, y) else {
            return Ok(None);
        };
        // Re-read: the tree may have changed while the user was choosing.
        Ok(self
            .tree()?
            .into_iter()
            .map(|w| w.info)
            .find(|w| &w.id.raw == id))
    }

    fn close_window(&self, window: &WindowInfo) -> Result<()> {
        // The id is parsed as a number, so nothing else can reach the command string.
        let id: u64 = window
            .id
            .raw
            .parse()
            .map_err(|_| comm(format!("`{}` is not a sway container id", window.id)))?;
        let results: Vec<CommandResult> = self.json(RUN_COMMAND, &format!("[con_id={id}] kill"))?;
        match results.first() {
            Some(r) if r.success => Ok(()),
            Some(r) => Err(Error::Target(format!(
                "sway refused to close {}: {}",
                window.id,
                r.error.as_deref().unwrap_or("no reason given")
            ))),
            None => Err(comm("empty reply to the kill command")),
        }
    }

    fn disconnect_client(&self, _window: &WindowInfo) -> Result<()> {
        Err(Error::Unsupported(
            "sway has no way to disconnect a client; use --force".into(),
        ))
    }
}
