//! Interactive point picker for compositors without a native "pick a window" request.
//!
//! It shows one transparent, full-output `wlr-layer-shell` surface per monitor, draws a red
//! outline around whatever rectangle the caller reports for the pointer position, and returns
//! the global position of the first left click. Esc, or any other button, cancels. The surface
//! only exists while picking and takes keyboard focus only for that time, so no global
//! shortcut or input capture outside the Wayland protocol is involved.
//!
//! The caller decides what is "under" a point (it knows the windows); this module only does
//! pointing.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::os::fd::AsFd;

use rustix::fs::{MemfdFlags, memfd_create};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_registry, wl_seat, wl_shm,
    wl_shm_pool, wl_surface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1::{self, WpCursorShapeDeviceV1},
    wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{self, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

use crate::error::{Error, Result};

const BTN_LEFT: u32 = 0x110;
const KEY_ESC: u32 = 1;
const BORDER: i32 = 3;

/// Rectangle in global layout coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// Where a monitor sits in the global layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputOrigin {
    pub name: String,
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Clicked { x: i32, y: i32 },
    Cancelled,
}

/// Premultiplied ARGB8888 (little endian) pixels for a `width`x`height` surface: fully
/// transparent except for an optional translucent, outlined highlight.
pub fn paint(width: u32, height: u32, highlight: Option<Rect>) -> Vec<u8> {
    let (w, h) = (width as i32, height as i32);
    let mut px = vec![0u8; (width as usize) * (height as usize) * 4];
    let Some(r) = highlight else { return px };
    let (x0, y0) = (r.x.max(0), r.y.max(0));
    let (x1, y1) = ((r.x + r.width).min(w), (r.y + r.height).min(h));
    for y in y0..y1 {
        for x in x0..x1 {
            let edge = x - r.x < BORDER
                || r.x + r.width - 1 - x < BORDER
                || y - r.y < BORDER
                || r.y + r.height - 1 - y < BORDER;
            // #ff454e: solid on the border, 19% (premultiplied) over the window body.
            let (alpha, red, green, blue) = if edge {
                (0xff, 0xff, 0x45, 0x4e)
            } else {
                (0x30, 0x30, 0x0d, 0x0e)
            };
            let i = ((y as usize) * (width as usize) + x as usize) * 4;
            px[i..i + 4].copy_from_slice(&[blue, green, red, alpha]);
        }
    }
    px
}

struct OutputInfo {
    wl_output: wl_output::WlOutput,
    name: Option<String>,
}

struct SurfaceState {
    wl_surface: wl_surface::WlSurface,
    layer: ZwlrLayerSurfaceV1,
    origin: (i32, i32),
    size: (u32, u32),
}

struct State {
    shm: wl_shm::WlShm,
    cursor_manager: Option<WpCursorShapeManagerV1>,
    cursor_device: Option<WpCursorShapeDeviceV1>,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    outputs: Vec<OutputInfo>,
    surfaces: Vec<SurfaceState>,
    /// Surface under the pointer and the pointer position local to it.
    current: Option<(usize, f64, f64)>,
    hover: Box<dyn Fn(i32, i32) -> Option<Rect>>,
    highlight: Option<Rect>,
    result: Option<Pick>,
    failure: Option<String>,
}

impl State {
    fn global_position(&self) -> Option<(i32, i32)> {
        let (idx, x, y) = self.current?;
        let origin = self.surfaces.get(idx)?.origin;
        Some((origin.0 + x as i32, origin.1 + y as i32))
    }

    fn redraw(&mut self, qh: &QueueHandle<State>) {
        for i in 0..self.surfaces.len() {
            self.draw(i, qh);
        }
    }

    fn draw(&mut self, index: usize, qh: &QueueHandle<State>) {
        let surface = &self.surfaces[index];
        let (w, h) = surface.size;
        if w == 0 || h == 0 {
            return;
        }
        let local = self.highlight.map(|r| Rect {
            x: r.x - surface.origin.0,
            y: r.y - surface.origin.1,
            ..r
        });
        let pixels = paint(w, h, local);
        match self.buffer_from(&pixels, w, h, qh) {
            Ok(buffer) => {
                surface.wl_surface.attach(Some(&buffer), 0, 0);
                surface.wl_surface.damage_buffer(0, 0, w as i32, h as i32);
                surface.wl_surface.commit();
                buffer.destroy();
            }
            Err(e) => self.failure = Some(format!("cannot draw the overlay: {e}")),
        }
    }

    /// A buffer whose pool is released immediately: the buffer stays valid.
    fn buffer_from(
        &self,
        pixels: &[u8],
        w: u32,
        h: u32,
        qh: &QueueHandle<State>,
    ) -> std::io::Result<wl_buffer::WlBuffer> {
        let fd = memfd_create("wayreaper-overlay", MemfdFlags::CLOEXEC)?;
        let mut file = File::from(fd);
        file.write_all(pixels)?;
        let pool = self
            .shm
            .create_pool(file.as_fd(), pixels.len() as i32, qh, ());
        let buffer = pool.create_buffer(
            0,
            w as i32,
            h as i32,
            (w * 4) as i32,
            wl_shm::Format::Argb8888,
            qh,
            (),
        );
        pool.destroy();
        Ok(buffer)
    }

    fn surface_index(&self, wl_surface: &wl_surface::WlSurface) -> Option<usize> {
        self.surfaces
            .iter()
            .position(|s| s.wl_surface.id() == wl_surface.id())
    }

    fn finish(&mut self, result: Pick) {
        if self.result.is_none() {
            self.result = Some(result);
        }
    }
}

/// Run the picker. `hover` maps a global position to the rectangle to outline (or `None`).
pub fn pick_point(
    origins: &[OutputOrigin],
    hover: impl Fn(i32, i32) -> Option<Rect> + 'static,
) -> Result<Pick> {
    let unsupported = |what: String| Error::Unsupported(what);
    let conn = Connection::connect_to_env()
        .map_err(|e| Error::BackendUnavailable(format!("cannot connect to Wayland: {e}")))?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)
        .map_err(|e| Error::BackendUnavailable(format!("Wayland registry: {e}")))?;
    let qh = queue.handle();

    let compositor: wl_compositor::WlCompositor = globals
        .bind(&qh, 1..=6, ())
        .map_err(|_| unsupported("the compositor has no wl_compositor".into()))?;
    let shm: wl_shm::WlShm = globals
        .bind(&qh, 1..=1, ())
        .map_err(|_| unsupported("the compositor has no wl_shm".into()))?;
    let layer_shell: ZwlrLayerShellV1 = globals.bind(&qh, 1..=4, ()).map_err(|_| {
        unsupported(
            "the compositor does not offer wlr-layer-shell, which the click picker needs".into(),
        )
    })?;
    let seat: wl_seat::WlSeat = globals
        .bind(&qh, 1..=7, ())
        .map_err(|_| unsupported("the compositor has no wl_seat".into()))?;
    let cursor_manager: Option<WpCursorShapeManagerV1> = globals.bind(&qh, 1..=1, ()).ok();

    let mut outputs = Vec::new();
    for global in globals.contents().clone_list() {
        if global.interface == "wl_output" {
            let wl_output = globals.registry().bind::<wl_output::WlOutput, _, _>(
                global.name,
                global.version.min(4),
                &qh,
                (),
            );
            outputs.push(OutputInfo {
                wl_output,
                name: None,
            });
        }
    }

    let mut state = State {
        shm,
        cursor_manager,
        cursor_device: None,
        pointer: None,
        keyboard: None,
        outputs,
        surfaces: Vec::new(),
        current: None,
        hover: Box::new(hover),
        highlight: None,
        result: None,
        failure: None,
    };

    // Output names arrive as events.
    queue
        .roundtrip(&mut state)
        .map_err(|e| Error::BackendUnavailable(format!("Wayland roundtrip: {e}")))?;

    let by_name: HashMap<&str, &OutputOrigin> =
        origins.iter().map(|o| (o.name.as_str(), o)).collect();
    let single = origins.len() == 1;
    let mut created = Vec::new();
    for info in &state.outputs {
        let origin = match info.name.as_deref().and_then(|n| by_name.get(n)) {
            Some(o) => (*o).clone(),
            // Compositors older than wl_output v4 send no name; with one monitor it is unambiguous.
            None if single && info.name.is_none() => origins[0].clone(),
            None => continue,
        };
        let wl_surface = compositor.create_surface(&qh, ());
        let layer = layer_shell.get_layer_surface(
            &wl_surface,
            Some(&info.wl_output),
            zwlr_layer_shell_v1::Layer::Overlay,
            "wayreaper".into(),
            &qh,
            created.len(),
        );
        layer.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.set_size(0, 0);
        wl_surface.commit();
        created.push(SurfaceState {
            wl_surface,
            layer,
            origin: (origin.x, origin.y),
            size: (0, 0),
        });
    }
    if created.is_empty() {
        return Err(Error::BackendUnavailable(
            "no Wayland output matches the compositor's monitor list".into(),
        ));
    }
    state.surfaces = created;
    let _ = seat; // kept alive by the queue; capabilities arrive as events

    while state.result.is_none() && state.failure.is_none() {
        queue
            .blocking_dispatch(&mut state)
            .map_err(|e| Error::BackendUnavailable(format!("Wayland dispatch: {e}")))?;
    }

    for s in &state.surfaces {
        s.layer.destroy();
        s.wl_surface.destroy();
    }
    let _ = conn.roundtrip();

    match (state.result, state.failure) {
        (Some(result), _) => Ok(result),
        (None, Some(msg)) => Err(Error::BackendUnavailable(msg)),
        (None, None) => Ok(Pick::Cancelled),
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_buffer::WlBuffer);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore ZwlrLayerShellV1);
delegate_noop!(State: ignore WpCursorShapeManagerV1);
delegate_noop!(State: ignore WpCursorShapeDeviceV1);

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
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event
            && let Some(info) = state.outputs.iter_mut().find(|o| &o.wl_output == output)
        {
            info.name = Some(name);
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, usize> for State {
    fn event(
        state: &mut Self,
        layer: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        index: &usize,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                layer.ack_configure(serial);
                if let Some(s) = state.surfaces.get_mut(*index) {
                    s.size = (width, height);
                }
                state.draw(*index, qh);
            }
            zwlr_layer_surface_v1::Event::Closed => state.finish(Pick::Cancelled),
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        else {
            return;
        };
        if caps.contains(wl_seat::Capability::Pointer) && state.pointer.is_none() {
            let pointer = seat.get_pointer(qh, ());
            state.cursor_device = state
                .cursor_manager
                .as_ref()
                .map(|m| m.get_pointer(&pointer, qh, ()));
            state.pointer = Some(pointer);
        }
        if caps.contains(wl_seat::Capability::Keyboard) && state.keyboard.is_none() {
            state.keyboard = Some(seat.get_keyboard(qh, ()));
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
            } => {
                if let Some(device) = &state.cursor_device {
                    device.set_shape(serial, wp_cursor_shape_device_v1::Shape::Crosshair);
                }
                if let Some(idx) = state.surface_index(&surface) {
                    state.current = Some((idx, surface_x, surface_y));
                    update_hover(state, qh);
                }
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                if let Some(cur) = &mut state.current {
                    cur.1 = surface_x;
                    cur.2 = surface_y;
                    update_hover(state, qh);
                }
            }
            wl_pointer::Event::Leave { .. } => {
                state.current = None;
                if state.highlight.take().is_some() {
                    state.redraw(qh);
                }
            }
            wl_pointer::Event::Button {
                button,
                state: WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } => match (button, state.global_position()) {
                (BTN_LEFT, Some((x, y))) => state.finish(Pick::Clicked { x, y }),
                _ => state.finish(Pick::Cancelled),
            },
            _ => {}
        }
    }
}

fn update_hover(state: &mut State, qh: &QueueHandle<State>) {
    let next = state
        .global_position()
        .and_then(|(x, y)| (state.hover)(x, y));
    if next != state.highlight {
        state.highlight = next;
        state.redraw(qh);
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key {
            key: KEY_ESC,
            state: WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } = event
        {
            state.finish(Pick::Cancelled);
        }
    }
}
