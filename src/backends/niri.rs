//! Niri backend over its documented IPC socket (`$NIRI_SOCKET`, newline-delimited JSON).
//!
//! Niri provides everything wayreaper needs natively: window list with PIDs, a compositor
//! driven `PickWindow` request, and a `CloseWindow` action. It has no "kill client" action,
//! so forceful termination goes through the process-level path in `core::action`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use rustix::net::sockopt::socket_peercred;
use serde::{Deserialize, Serialize};

use crate::backends::WindowBackend;
use crate::core::capabilities::{BackendCapabilities, Support};
use crate::core::window::{Size, WindowId, WindowInfo};
use crate::error::{Error, Result};

const NAME: &str = "niri";

#[derive(Debug, Serialize)]
enum Request {
    Version,
    Windows,
    Workspaces,
    FocusedWindow,
    PickWindow,
    Action(Action),
}

#[derive(Debug, Serialize)]
enum Action {
    CloseWindow { id: u64 },
}

#[derive(Debug, Deserialize)]
enum Response {
    Handled,
    Version(String),
    Windows(Vec<NiriWindow>),
    Workspaces(Vec<NiriWorkspace>),
    FocusedWindow(Option<NiriWindow>),
    PickedWindow(Option<NiriWindow>),
}

#[derive(Debug, Deserialize)]
struct NiriWindow {
    id: u64,
    title: Option<String>,
    app_id: Option<String>,
    pid: Option<i64>,
    workspace_id: Option<u64>,
    #[serde(default)]
    is_focused: bool,
    #[serde(default)]
    is_floating: bool,
    layout: Option<NiriLayout>,
}

#[derive(Debug, Deserialize)]
struct NiriLayout {
    window_size: (u32, u32),
}

#[derive(Debug, Deserialize)]
struct NiriWorkspace {
    id: u64,
    idx: u8,
    name: Option<String>,
    output: Option<String>,
}

pub struct NiriBackend {
    socket: PathBuf,
}

impl NiriBackend {
    /// Connect and verify the socket answers like niri (do not trust the env var alone).
    pub fn connect(socket: impl Into<PathBuf>) -> Result<Self> {
        let backend = Self {
            socket: socket.into(),
        };
        backend.version()?;
        Ok(backend)
    }

    pub fn version(&self) -> Result<String> {
        match self.call(&Request::Version)? {
            Response::Version(v) => Ok(v),
            other => Err(comm(format!("unexpected reply to Version: {other:?}"))),
        }
    }

    fn open(&self) -> Result<UnixStream> {
        UnixStream::connect(&self.socket)
            .map_err(|e| comm(format!("cannot connect to {}: {e}", self.socket.display())))
    }

    fn call(&self, request: &Request) -> Result<Response> {
        let mut stream = self.open()?;
        let mut line = serde_json::to_vec(request).map_err(|e| comm(e.to_string()))?;
        line.push(b'\n');
        stream.write_all(&line).map_err(|e| comm(e.to_string()))?;

        let mut reply = String::new();
        let n = BufReader::new(stream)
            .read_line(&mut reply)
            .map_err(|e| comm(e.to_string()))?;
        if n == 0 {
            return Err(comm("connection closed without a reply".into()));
        }
        let parsed: std::result::Result<Response, String> = serde_json::from_str(&reply)
            .map_err(|e| comm(format!("invalid reply ({e}): {}", reply.trim())))?;
        parsed.map_err(|msg| comm(format!("niri returned an error: {msg}")))
    }

    fn workspaces(&self) -> Result<HashMap<u64, NiriWorkspace>> {
        match self.call(&Request::Workspaces)? {
            Response::Workspaces(ws) => Ok(ws.into_iter().map(|w| (w.id, w)).collect()),
            other => Err(comm(format!("unexpected reply to Workspaces: {other:?}"))),
        }
    }

    fn convert(&self, windows: Vec<NiriWindow>) -> Result<Vec<WindowInfo>> {
        if windows.is_empty() {
            return Ok(Vec::new());
        }
        let workspaces = self.workspaces()?;
        Ok(windows
            .into_iter()
            .map(|w| to_window_info(w, &workspaces))
            .collect())
    }
}

fn comm(message: String) -> Error {
    Error::Communication {
        backend: NAME,
        message,
    }
}

fn to_window_info(w: NiriWindow, workspaces: &HashMap<u64, NiriWorkspace>) -> WindowInfo {
    let workspace = w.workspace_id.and_then(|id| workspaces.get(&id));
    WindowInfo {
        id: WindowId {
            backend: NAME,
            raw: w.id.to_string(),
        },
        backend: NAME,
        app_id: w.app_id,
        title: w.title,
        pid: w.pid.and_then(|p| u32::try_from(p).ok()).filter(|p| *p > 0),
        workspace: workspace.map(|ws| ws.name.clone().unwrap_or_else(|| ws.idx.to_string())),
        monitor: workspace.and_then(|ws| ws.output.clone()),
        size: w.layout.map(|l| Size {
            width: l.window_size.0,
            height: l.window_size.1,
        }),
        position: None,
        focused: Some(w.is_focused),
        floating: Some(w.is_floating),
        client: None,
    }
}

impl WindowBackend for NiriBackend {
    fn name(&self) -> &'static str {
        NAME
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            list_windows: Support::Supported,
            focused_window: Support::Supported,
            interactive_select: Support::Supported,
            process_id: Support::Supported,
            geometry: Support::Partial("window size only, no absolute position"),
            graceful_close: Support::Supported,
            disconnect_client: Support::NotSupportedByCompositor,
            visual_highlight: Support::NotImplemented,
            custom_cursor: Support::NotImplemented,
            cancel: Support::Supported,
            inspect: Support::Supported,
        }
    }

    fn compositor_version(&self) -> Option<String> {
        self.version().ok()
    }

    fn compositor_pid(&self) -> Result<Option<u32>> {
        let stream = self.open()?;
        let cred = socket_peercred(&stream).map_err(|e| comm(format!("SO_PEERCRED: {e}")))?;
        Ok(Some(cred.pid.as_raw_nonzero().get() as u32))
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        match self.call(&Request::Windows)? {
            Response::Windows(w) => self.convert(w),
            other => Err(comm(format!("unexpected reply to Windows: {other:?}"))),
        }
    }

    fn focused_window(&self) -> Result<Option<WindowInfo>> {
        match self.call(&Request::FocusedWindow)? {
            Response::FocusedWindow(w) => Ok(self.convert(w.into_iter().collect())?.pop()),
            other => Err(comm(format!(
                "unexpected reply to FocusedWindow: {other:?}"
            ))),
        }
    }

    fn pick_window(&self) -> Result<Option<WindowInfo>> {
        match self.call(&Request::PickWindow)? {
            Response::PickedWindow(w) => Ok(self.convert(w.into_iter().collect())?.pop()),
            other => Err(comm(format!("unexpected reply to PickWindow: {other:?}"))),
        }
    }

    fn disconnect_client(&self, _window: &WindowInfo) -> Result<()> {
        Err(Error::Unsupported(
            "niri has no action to disconnect a client; use --force".into(),
        ))
    }

    fn close_window(&self, window: &WindowInfo) -> Result<()> {
        let id = window
            .id
            .raw
            .parse()
            .map_err(|_| comm(format!("`{}` is not a niri window id", window.id)))?;
        match self.call(&Request::Action(Action::CloseWindow { id }))? {
            Response::Handled => Ok(()),
            other => Err(comm(format!("unexpected reply to CloseWindow: {other:?}"))),
        }
    }
}
