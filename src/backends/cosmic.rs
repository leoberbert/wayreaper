//! COSMIC backend (`cosmic-comp`) over Wayland protocols.
//!
//! `cosmic-comp` lists windows through `ext-foreign-toplevel-list-v1` plus the COSMIC
//! extensions `zcosmic_toplevel_info_v1` (state and geometry) and `zcosmic_toplevel_manager_v1`
//! (close). None of them reports a PID, so windows carry `pid: None` and process-level actions
//! are refused by [`crate::core::action`]; only a graceful close is available. The click is
//! done by [`crate::overlay`] and mapped to a window with the reported geometry, which COSMIC
//! gives relative to each output.
//!
//! Every operation opens its own short-lived connection and reads a fresh snapshot.

use cosmic_protocols::toplevel_info::v1::client::{
    zcosmic_toplevel_handle_v1::{self, ZcosmicToplevelHandleV1},
    zcosmic_toplevel_info_v1::{self, ZcosmicToplevelInfoV1},
};
use cosmic_protocols::toplevel_management::v1::client::zcosmic_toplevel_manager_v1::{
    self, ZcosmicToplevelManagerV1,
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::net::sockopt::socket_peercred;
use wayland_client::backend::ObjectId;
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, event_created_child};
use wayland_protocols::ext::foreign_toplevel_list::v1::client::{
    ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
    ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
};

use std::time::{Duration, Instant};

use crate::backends::WindowBackend;
use crate::core::capabilities::{BackendCapabilities, Support};
use crate::core::window::{Position, Size, WindowId, WindowInfo};
use crate::error::{Error, Result};
use crate::overlay::{self, OutputOrigin, Pick, Rect};

const NAME: &str = "cosmic";
/// `cosmic-comp` answers `get_cosmic_toplevel` on its next loop turn, after a `sync` reply, so
/// roundtrips alone never see the state; wait for it, but never longer than this.
const STATE_WAIT: Duration = Duration::from_secs(2);
/// `zcosmic_toplevel_handle_v1.state` values.
const STATE_MINIMIZED: u32 = 1;
const STATE_ACTIVATED: u32 = 2;
/// `zcosmic_toplevel_manager_v1` capability announcing the `close` request.
const CAPABILITY_CLOSE: u32 = 1;

/// A monitor and where it sits in the global layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputSnapshot {
    /// Protocol object id of the `wl_output`, the key geometry events refer to.
    pub id: u32,
    pub name: Option<String>,
    pub x: i32,
    pub y: i32,
}

/// Everything the compositor said about one toplevel, as plain data.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToplevelSnapshot {
    pub identifier: Option<String>,
    pub title: Option<String>,
    pub app_id: Option<String>,
    /// `None` until the compositor has sent the `state` event.
    pub states: Option<Vec<u32>>,
    /// `(output id, x, y, width, height)`, relative to that output.
    pub geometry: Vec<(u32, i32, i32, i32, i32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CosmicWindow {
    pub info: WindowInfo,
    /// Global layout coordinates; `None` when the compositor reported no geometry.
    pub rect: Option<Rect>,
    pub minimized: bool,
}

/// The `state` event carries an array of native-endian `u32`.
pub fn decode_states(raw: &[u8]) -> Vec<u32> {
    raw.as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_ne_bytes(*c))
        .collect()
}

/// `None` when the state was never reported: neither focus nor minimisation can be told.
fn has_state(states: &Option<Vec<u32>>, wanted: u32) -> Option<bool> {
    states.as_ref().map(|s| s.contains(&wanted))
}

/// Build the compositor-independent view. Toplevels without an identifier cannot be addressed
/// later and are dropped. With several geometries (a window on more than one output) the first
/// reported one is used.
pub fn windows_from_snapshots(
    toplevels: &[ToplevelSnapshot],
    outputs: &[OutputSnapshot],
) -> Vec<CosmicWindow> {
    toplevels
        .iter()
        .filter_map(|t| {
            let identifier = t.identifier.clone()?;
            let placed = t.geometry.first().and_then(|&(output, x, y, w, h)| {
                let origin = outputs.iter().find(|o| o.id == output)?;
                Some((origin, x, y, w, h))
            });
            let (rect, monitor) = match placed {
                Some((origin, x, y, w, h)) if w > 0 && h > 0 => (
                    Some(Rect {
                        x: origin.x + x,
                        y: origin.y + y,
                        width: w,
                        height: h,
                    }),
                    origin.name.clone(),
                ),
                Some((origin, ..)) => (None, origin.name.clone()),
                None => (None, None),
            };
            Some(CosmicWindow {
                minimized: has_state(&t.states, STATE_MINIMIZED) == Some(true),
                rect,
                info: WindowInfo {
                    id: WindowId {
                        backend: NAME,
                        raw: identifier,
                    },
                    backend: NAME,
                    app_id: t.app_id.clone().filter(|s| !s.is_empty()),
                    title: t.title.clone().filter(|s| !s.is_empty()),
                    pid: None,
                    workspace: None,
                    monitor,
                    size: rect.map(|r| Size {
                        width: r.width as u32,
                        height: r.height as u32,
                    }),
                    position: rect.map(|r| Position { x: r.x, y: r.y }),
                    focused: has_state(&t.states, STATE_ACTIVATED),
                    floating: None,
                    client: None,
                },
            })
        })
        .collect()
}

/// Windows the pointer can land on, topmost first. COSMIC reports no stacking order, so the
/// focused window goes first and the rest keep the order the compositor listed them in.
pub fn clickable(windows: &[CosmicWindow]) -> Vec<(String, Rect)> {
    let mut shown: Vec<&CosmicWindow> = windows
        .iter()
        .filter(|w| !w.minimized && w.rect.is_some())
        .collect();
    shown.sort_by_key(|w| w.info.focused != Some(true));
    shown
        .into_iter()
        .filter_map(|w| Some((w.info.id.raw.clone(), w.rect?)))
        .collect()
}

/// Topmost window containing the point.
pub fn hit(windows: &[(String, Rect)], x: i32, y: i32) -> Option<&(String, Rect)> {
    windows.iter().find(|(_, r)| r.contains(x, y))
}

struct OutputRecord {
    proxy: wl_output::WlOutput,
    name: Option<String>,
    x: i32,
    y: i32,
}

struct Entry {
    foreign: ExtForeignToplevelHandleV1,
    cosmic: ZcosmicToplevelHandleV1,
    closed: bool,
    snapshot: ToplevelSnapshot,
}

struct State {
    info: ZcosmicToplevelInfoV1,
    manager: Option<ZcosmicToplevelManagerV1>,
    capabilities: Vec<u32>,
    outputs: Vec<OutputRecord>,
    toplevels: Vec<Entry>,
}

impl State {
    fn entry(&mut self, foreign: &ObjectId) -> Option<&mut Entry> {
        self.toplevels
            .iter_mut()
            .find(|e| &e.foreign.id() == foreign)
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(record) = state.outputs.iter_mut().find(|o| &o.proxy == proxy) else {
            return;
        };
        match event {
            wl_output::Event::Geometry { x, y, .. } => {
                record.x = x;
                record.y = y;
            }
            wl_output::Event::Name { name } => record.name = Some(name),
            _ => {}
        }
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtForeignToplevelListV1,
        event: ext_foreign_toplevel_list_v1::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let ext_foreign_toplevel_list_v1::Event::Toplevel { toplevel } = event {
            let cosmic = state.info.get_cosmic_toplevel(&toplevel, qh, toplevel.id());
            state.toplevels.push(Entry {
                foreign: toplevel,
                cosmic,
                closed: false,
                snapshot: ToplevelSnapshot::default(),
            });
        }
    }

    event_created_child!(State, ExtForeignToplevelListV1, [
        ext_foreign_toplevel_list_v1::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ExtForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        proxy: &ExtForeignToplevelHandleV1,
        event: ext_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(entry) = state.entry(&proxy.id()) else {
            return;
        };
        match event {
            ext_foreign_toplevel_handle_v1::Event::Closed => entry.closed = true,
            ext_foreign_toplevel_handle_v1::Event::Title { title } => {
                entry.snapshot.title = Some(title)
            }
            ext_foreign_toplevel_handle_v1::Event::AppId { app_id } => {
                entry.snapshot.app_id = Some(app_id)
            }
            ext_foreign_toplevel_handle_v1::Event::Identifier { identifier } => {
                entry.snapshot.identifier = Some(identifier)
            }
            _ => {}
        }
    }
}

impl Dispatch<ZcosmicToplevelInfoV1, ()> for State {
    // Bound at version 2 or later, where toplevels arrive through the foreign list and this
    // object only announces `done`.
    fn event(
        _: &mut Self,
        _: &ZcosmicToplevelInfoV1,
        _: zcosmic_toplevel_info_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZcosmicToplevelHandleV1, ObjectId> for State {
    fn event(
        state: &mut Self,
        _: &ZcosmicToplevelHandleV1,
        event: zcosmic_toplevel_handle_v1::Event,
        foreign: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(entry) = state.entry(foreign) else {
            return;
        };
        match event {
            zcosmic_toplevel_handle_v1::Event::State { state } => {
                entry.snapshot.states = Some(decode_states(&state))
            }
            zcosmic_toplevel_handle_v1::Event::Geometry {
                output,
                x,
                y,
                width,
                height,
            } => {
                let output = output.id().protocol_id();
                let geometry = (output, x, y, width, height);
                match entry.snapshot.geometry.iter_mut().find(|g| g.0 == output) {
                    Some(slot) => *slot = geometry,
                    None => entry.snapshot.geometry.push(geometry),
                }
            }
            zcosmic_toplevel_handle_v1::Event::Closed => entry.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<ZcosmicToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZcosmicToplevelManagerV1,
        event: zcosmic_toplevel_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zcosmic_toplevel_manager_v1::Event::Capabilities { capabilities } = event {
            state.capabilities = decode_states(&capabilities);
        }
    }
}

/// One connection with a fully read snapshot of outputs and toplevels.
struct Session {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
}

impl Session {
    fn open() -> Result<Self> {
        let conn = Connection::connect_to_env()
            .map_err(|e| Error::BackendUnavailable(format!("cannot connect to Wayland: {e}")))?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn)
            .map_err(|e| Error::BackendUnavailable(format!("Wayland registry: {e}")))?;
        let qh = queue.handle();

        let missing = |what: &str| {
            Error::BackendUnavailable(format!(
                "the compositor does not offer {what}; is this cosmic-comp?"
            ))
        };
        let info: ZcosmicToplevelInfoV1 = globals
            .bind(&qh, 2..=3, ())
            .map_err(|_| missing("zcosmic_toplevel_info_v1 version 2"))?;
        let _list: ExtForeignToplevelListV1 = globals
            .bind(&qh, 1..=1, ())
            .map_err(|_| missing("ext_foreign_toplevel_list_v1"))?;
        let manager: Option<ZcosmicToplevelManagerV1> = globals.bind(&qh, 1..=1, ()).ok();

        let mut state = State {
            info,
            manager,
            capabilities: Vec::new(),
            outputs: bind_outputs(&globals, &qh),
            toplevels: Vec::new(),
        };
        // 1: outputs, capabilities and the toplevel list (the COSMIC handles are requested
        // while handling it). 2: the foreign handle details queued behind them.
        for _ in 0..2 {
            queue.roundtrip(&mut state).map_err(comm)?;
        }
        let mut session = Self { conn, queue, state };
        session.wait_for_state(STATE_WAIT)?;
        Ok(session)
    }

    /// Dispatch events until every live toplevel has reported its state, or `budget` runs out.
    /// A timeout is not an error: whatever was not reported stays `None`.
    fn wait_for_state(&mut self, budget: Duration) -> Result<()> {
        let deadline = Instant::now() + budget;
        loop {
            self.queue.dispatch_pending(&mut self.state).map_err(comm)?;
            let pending = self
                .state
                .toplevels
                .iter()
                .any(|e| !e.closed && e.snapshot.states.is_none());
            if !pending {
                return Ok(());
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return Ok(());
            };
            self.conn.flush().map_err(comm)?;
            // `None`: events were already queued by another reader; dispatch them first.
            let Some(guard) = self.conn.prepare_read() else {
                continue;
            };
            let timeout = Timespec {
                tv_sec: left.as_secs() as _,
                tv_nsec: left.subsec_nanos() as _,
            };
            let readable = {
                let fd = guard.connection_fd();
                let mut fds = [PollFd::new(&fd, PollFlags::IN)];
                poll(&mut fds, Some(&timeout))
            };
            match readable {
                Ok(n) if n > 0 => {
                    guard.read().map_err(comm)?;
                }
                Ok(_) => return Ok(()),
                // Dropping the guard cancels the read; the loop dispatches and retries.
                Err(e) if e == rustix::io::Errno::INTR => {}
                Err(e) => return Err(comm(e)),
            }
        }
    }

    fn outputs(&self) -> Vec<OutputSnapshot> {
        self.state
            .outputs
            .iter()
            .map(|o| OutputSnapshot {
                id: o.proxy.id().protocol_id(),
                name: o.name.clone(),
                x: o.x,
                y: o.y,
            })
            .collect()
    }

    fn windows(&self) -> Vec<CosmicWindow> {
        let live: Vec<ToplevelSnapshot> = self
            .state
            .toplevels
            .iter()
            .filter(|e| !e.closed)
            .map(|e| e.snapshot.clone())
            .collect();
        windows_from_snapshots(&live, &self.outputs())
    }
}

fn bind_outputs(globals: &GlobalList, qh: &QueueHandle<State>) -> Vec<OutputRecord> {
    globals
        .contents()
        .clone_list()
        .into_iter()
        .filter(|g| g.interface == "wl_output")
        .map(|g| OutputRecord {
            proxy: globals.registry().bind::<wl_output::WlOutput, _, _>(
                g.name,
                g.version.min(4),
                qh,
                (),
            ),
            name: None,
            x: 0,
            y: 0,
        })
        .collect()
}

fn comm(e: impl std::fmt::Display) -> Error {
    Error::Communication {
        backend: NAME,
        message: e.to_string(),
    }
}

pub struct CosmicBackend;

impl CosmicBackend {
    /// Connect and verify the compositor offers the COSMIC toplevel protocols.
    pub fn connect() -> Result<Self> {
        Session::open()?;
        Ok(Self)
    }
}

impl WindowBackend for CosmicBackend {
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
            process_id: Support::NotSupportedByCompositor,
            geometry: Support::Supported,
            graceful_close: Support::Supported,
            disconnect_client: Support::NotSupportedByCompositor,
            visual_highlight: Support::Supported,
            custom_cursor: Support::Supported,
            cancel: Support::Supported,
            inspect: Support::Partial("COSMIC reports no PID, so process details are unavailable"),
        }
    }

    fn compositor_version(&self) -> Option<String> {
        None
    }

    fn compositor_pid(&self) -> Result<Option<u32>> {
        let session = Session::open()?;
        let cred = socket_peercred(session.conn.backend().poll_fd())
            .map_err(|e| comm(format!("SO_PEERCRED: {e}")))?;
        Ok(Some(cred.pid.as_raw_nonzero().get() as u32))
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        Ok(Session::open()?
            .windows()
            .into_iter()
            .map(|w| w.info)
            .collect())
    }

    fn focused_window(&self) -> Result<Option<WindowInfo>> {
        Ok(Session::open()?
            .windows()
            .into_iter()
            .map(|w| w.info)
            .find(|w| w.focused == Some(true)))
    }

    fn pick_window(&self) -> Result<Option<WindowInfo>> {
        let session = Session::open()?;
        let windows = session.windows();
        let candidates = clickable(&windows);
        let origins: Vec<OutputOrigin> = session
            .outputs()
            .into_iter()
            .map(|o| OutputOrigin {
                name: o.name.unwrap_or_default(),
                x: o.x,
                y: o.y,
            })
            .collect();
        drop(session);

        let for_hover = candidates.clone();
        let pick = overlay::pick_point(&origins, move |x, y| hit(&for_hover, x, y).map(|w| w.1))?;
        let Pick::Clicked { x, y } = pick else {
            return Ok(None);
        };
        let Some((id, _)) = hit(&candidates, x, y) else {
            return Ok(None);
        };
        // Re-read: the window list may have changed while the user was choosing.
        Ok(Session::open()?
            .windows()
            .into_iter()
            .map(|w| w.info)
            .find(|w| &w.id.raw == id))
    }

    fn close_window(&self, window: &WindowInfo) -> Result<()> {
        let mut session = Session::open()?;
        let Some(entry) = session
            .state
            .toplevels
            .iter()
            .find(|e| !e.closed && e.snapshot.identifier.as_deref() == Some(&window.id.raw))
        else {
            return Err(Error::Target(format!(
                "window {} no longer exists",
                window.id
            )));
        };
        let Some(manager) = &session.state.manager else {
            return Err(Error::Unsupported(
                "the compositor does not offer zcosmic_toplevel_manager_v1, so it cannot close windows"
                    .into(),
            ));
        };
        // The protocol says unsupported requests are ignored; reporting "sent" for one would lie.
        if !session.state.capabilities.contains(&CAPABILITY_CLOSE) {
            return Err(Error::Unsupported(
                "cosmic-comp does not advertise the close capability".into(),
            ));
        }
        manager.close(&entry.cosmic);
        session.queue.roundtrip(&mut session.state).map_err(comm)?;
        Ok(())
    }

    fn disconnect_client(&self, _window: &WindowInfo) -> Result<()> {
        Err(Error::Unsupported(
            "cosmic has no way to disconnect a client; its windows report no PID, so only --graceful is available"
                .into(),
        ))
    }
}
