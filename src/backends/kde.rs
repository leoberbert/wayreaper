//! KDE Plasma backend over KWin's D-Bus interface (`org.kde.KWin`).
//!
//! * Interactive pick: `queryWindowInfo` (native; PID, UUID, geometry).
//! * Re-check one window: `getWindowInfo(uuid)` (native).
//! * Listing, focused window and graceful close have no D-Bus method, so they run a short
//!   KWin script. The script is written to the runtime directory, loaded through
//!   `org.kde.kwin.Scripting`, reports back by calling a temporary D-Bus service owned by
//!   this process, and is unloaded and deleted right after. Nothing stays installed.
//!
//! Process-level actions use the shared pidfd path.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use serde::Deserialize;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::OwnedValue;

use crate::backends::WindowBackend;
use crate::core::capabilities::{BackendCapabilities, Support};
use crate::core::window::{Position, Size, WindowId, WindowInfo};
use crate::error::{Error, Result};

const NAME: &str = "kde";
const KWIN_BUS: &str = "org.kde.KWin";
const USER_CANCEL: &str = "org.kde.KWin.Error.UserCancel";
const RECEIVER_PATH: &str = "/org/wayreaper/Receiver";
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(5);

/// Property map returned by `queryWindowInfo` / `getWindowInfo`.
pub type InfoMap = HashMap<String, OwnedValue>;

pub struct KdeBackend {
    conn: Connection,
}

/// Receives the JSON a KWin script reports.
struct Receiver {
    tx: Mutex<mpsc::Sender<String>>,
}

#[zbus::interface(name = "org.wayreaper.Receiver1")]
impl Receiver {
    fn report(&self, payload: String) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(payload);
        }
    }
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

    /// Run `body` as a KWin script and return the JSON it reports.
    fn run_script(&self, body: &str) -> Result<String> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let service = format!("org.wayreaper.Receiver{pid}x{n}");
        let plugin = format!("wayreaper-{pid}-{n}");
        let file = script_dir().join(format!("{plugin}.js"));

        let (tx, rx) = mpsc::channel();
        let server = self.conn.object_server();
        server
            .at(RECEIVER_PATH, Receiver { tx: Mutex::new(tx) })
            .map_err(comm)?;

        let result = (|| {
            self.conn.request_name(service.as_str()).map_err(comm)?;
            write_private(&file, &script_source(&service, body)).map_err(comm)?;
            let scripting =
                Proxy::new(&self.conn, KWIN_BUS, "/Scripting", "org.kde.kwin.Scripting")
                    .map_err(comm)?;
            let id: i32 = scripting
                .call(
                    "loadScript",
                    &(file.to_string_lossy().as_ref(), plugin.as_str()),
                )
                .map_err(comm)?;
            if id < 0 {
                return Err(comm("KWin refused to load the script"));
            }
            Proxy::new(
                &self.conn,
                KWIN_BUS,
                format!("/Scripting/Script{id}"),
                "org.kde.kwin.Script",
            )
            .map_err(comm)?
            .call::<_, _, ()>("run", &())
            .map_err(comm)?;
            rx.recv_timeout(SCRIPT_TIMEOUT)
                .map_err(|_| comm("the KWin script did not report back in time"))
        })();

        // Always clean up, whatever happened above.
        if let Ok(scripting) =
            Proxy::new(&self.conn, KWIN_BUS, "/Scripting", "org.kde.kwin.Scripting")
        {
            let _ = scripting.call::<_, _, bool>("unloadScript", &(plugin.as_str(),));
        }
        let _ = fs::remove_file(&file);
        let _ = server.remove::<Receiver, _>(RECEIVER_PATH);
        let _ = self.conn.release_name(service.as_str());
        result
    }
}

fn script_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// Owner-only file: the script runs inside the compositor.
fn write_private(path: &PathBuf, contents: &str) -> std::io::Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(contents.as_bytes())
}

fn comm(e: impl std::fmt::Display) -> Error {
    Error::Communication {
        backend: NAME,
        message: e.to_string(),
    }
}

/// Wrap `body` with the reporting helpers. `service` is generated by this process.
fn script_source(service: &str, body: &str) -> String {
    format!(
        r#"(function () {{
  function send(payload) {{
    callDBus("{service}", "{RECEIVER_PATH}", "org.wayreaper.Receiver1", "Report", JSON.stringify(payload));
  }}
  function listed(w) {{ return w.normalWindow || w.dialog; }}
  function describe(w) {{
    var g = w.frameGeometry;
    return {{
      id: String(w.internalId),
      pid: w.pid,
      app_id: String(w.resourceClass),
      desktop_file: String(w.desktopFileName),
      title: String(w.caption),
      x: g.x, y: g.y, width: g.width, height: g.height,
      focused: !!w.active,
      workspace: w.desktops.length > 0 ? w.desktops[0].x11DesktopNumber : null,
      monitor: w.output ? String(w.output.name) : null
    }};
  }}
  try {{
{body}
  }} catch (e) {{
    send({{ error: String(e) }});
  }}
}})();
"#
    )
}

/// Script body that reports every normal window.
pub fn list_script_body() -> &'static str {
    "    var out = [];\n\
     var all = workspace.windowList();\n\
     for (var i = 0; i < all.length; i++) { if (listed(all[i])) out.push(describe(all[i])); }\n\
     send({ windows: out });"
}

/// Script body that reports the active window, if it is a normal one.
pub fn focused_script_body() -> &'static str {
    "    var a = workspace.activeWindow;\n\
     send({ windows: (a && listed(a)) ? [describe(a)] : [] });"
}

/// Script body that asks one window to close. `id` is a KWin UUID; anything else is
/// rejected so nothing but hex digits, braces and dashes is ever put into the script.
pub fn close_script_body(id: &str) -> Result<String> {
    let valid = !id.is_empty()
        && id.len() <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_hexdigit() || c == '{' || c == '}' || c == '-');
    if !valid {
        return Err(comm(format!("`{id}` is not a KWin window UUID")));
    }
    Ok(format!(
        "    var all = workspace.windowList();\n\
         var done = false;\n\
         for (var i = 0; i < all.length; i++) {{\n\
           if (String(all[i].internalId) === \"{id}\") {{ all[i].closeWindow(); done = true; break; }}\n\
         }}\n\
         send({{ ok: done }});"
    ))
}

/// What a KWin script reports.
#[derive(Debug, Deserialize)]
struct Reply {
    windows: Option<Vec<ScriptWindow>>,
    ok: Option<bool>,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ScriptWindow {
    id: String,
    pid: Option<i64>,
    app_id: Option<String>,
    desktop_file: Option<String>,
    title: Option<String>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    focused: bool,
    workspace: Option<i64>,
    monitor: Option<String>,
}

impl ScriptWindow {
    fn into_info(self) -> WindowInfo {
        let clean = |s: Option<String>| s.filter(|s| !s.is_empty() && s != "undefined");
        let nonneg = |v: f64| (v >= 0.0).then_some(v as u32);
        WindowInfo {
            id: WindowId {
                backend: NAME,
                raw: self.id,
            },
            backend: NAME,
            app_id: clean(self.app_id).or_else(|| clean(self.desktop_file)),
            title: clean(self.title),
            pid: self
                .pid
                .and_then(|p| u32::try_from(p).ok())
                .filter(|p| *p > 0),
            workspace: self.workspace.filter(|w| *w > 0).map(|w| w.to_string()),
            monitor: clean(self.monitor),
            size: nonneg(self.width)
                .zip(nonneg(self.height))
                .map(|(width, height)| Size { width, height }),
            position: Some(Position {
                x: self.x as i32,
                y: self.y as i32,
            }),
            focused: Some(self.focused),
            floating: None,
            client: None,
        }
    }
}

fn parse_reply(json: &str) -> Result<Reply> {
    let reply: Reply = serde_json::from_str(json)
        .map_err(|e| comm(format!("invalid report from the KWin script: {e}")))?;
    match reply.error {
        Some(e) => Err(comm(format!("the KWin script failed: {e}"))),
        None => Ok(reply),
    }
}

/// Windows reported by a list/focused script.
pub fn parse_script_windows(json: &str) -> Result<Vec<WindowInfo>> {
    let reply = parse_reply(json)?;
    Ok(reply
        .windows
        .ok_or_else(|| comm("the KWin script reported no window list"))?
        .into_iter()
        .map(ScriptWindow::into_info)
        .collect())
}

/// Whether a close script found the window.
pub fn parse_script_ok(json: &str) -> Result<bool> {
    Ok(parse_reply(json)?.ok.unwrap_or(false))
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

impl WindowBackend for KdeBackend {
    fn name(&self) -> &'static str {
        NAME
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            list_windows: Support::Supported,
            focused_window: Support::Supported,
            interactive_select: Support::Supported,
            process_id: Support::Supported,
            geometry: Support::Supported,
            graceful_close: Support::Supported,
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
        parse_script_windows(&self.run_script(list_script_body())?)
    }

    fn focused_window(&self) -> Result<Option<WindowInfo>> {
        Ok(
            parse_script_windows(&self.run_script(focused_script_body())?)?
                .into_iter()
                .next(),
        )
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

    fn close_window(&self, window: &WindowInfo) -> Result<()> {
        let body = close_script_body(&window.id.raw)?;
        if parse_script_ok(&self.run_script(&body)?)? {
            Ok(())
        } else {
            Err(Error::Target(format!(
                "window {} no longer exists",
                window.id
            )))
        }
    }

    fn disconnect_client(&self, _window: &WindowInfo) -> Result<()> {
        Err(Error::Unsupported(
            "KWin can only disconnect a client interactively (killWindow), not by window id; use --force"
                .into(),
        ))
    }

    fn window(&self, id: &WindowId) -> Result<Option<WindowInfo>> {
        let map: InfoMap = self
            .kwin()?
            .call("getWindowInfo", &(id.raw.as_str(),))
            .map_err(comm)?;
        Ok(window_from_info(&map))
    }
}
