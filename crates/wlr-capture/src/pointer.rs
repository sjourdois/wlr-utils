//! Setting the cursor image for a seat's pointer.
//!
//! The cursor image is the focused client's to set: it is undefined after each
//! `wl_pointer.enter` until that client sets one, so a surface that never sets one
//! inherits whatever the previous client left — including nothing at all. [`Pointer`]
//! pairs the seat's pointer with a `cursor-shape-v1` device, holds the [`Cursor`] the
//! host wants, and re-sends it on every enter.
//!
//! `cursor-shape-v1` names the usual shapes only. A cursor it has no shape for — the
//! eyedropper's — is the cursor theme's own image, attached to a surface of ours.

use std::os::fd::OwnedFd;
use std::sync::Arc;

use smithay_client_toolkit::globals::GlobalData;
use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
    wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
};
use smithay_client_toolkit::seat::SeatState;
use smithay_client_toolkit::seat::pointer::{
    PointerData, PointerEvent, PointerEventKind, PointerHandler, cursor_shape::CursorShapeManager,
};
use wayland_client::backend::protocol::Message;
use wayland_client::backend::{Backend, ObjectData, ObjectId};
use wayland_client::globals::GlobalList;
use wayland_client::protocol::{
    wl_compositor::{self, WlCompositor},
    wl_pointer::WlPointer,
    wl_registry,
    wl_seat::WlSeat,
    wl_shm::WlShm,
    wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_cursor::CursorTheme;

pub use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape;

/// What the cursor shows over the host's surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    /// A shape the compositor draws.
    Shape(Shape),
    /// The eyedropper: the cursor theme's `color-picker` image, or the crosshair when
    /// the theme has none.
    ColorPicker,
}

impl From<Shape> for Cursor {
    fn from(shape: Shape) -> Self {
        Cursor::Shape(shape)
    }
}

/// A seat's pointer and the device that sets its cursor image.
///
/// [`new`](Self::new) binds the cursor-shape global up front; the pointer follows
/// from [`create`](Self::create) once the seat announces the capability.
pub struct Pointer {
    /// Bound before the pointer exists, and kept to make its device with.
    manager: Option<CursorShapeManager>,
    pointer: Option<Bound>,
    cursor: Cursor,
    themed: Option<Themed>,
    /// Buffer scale of the output the pointer is on, for the theme's images.
    scale: u32,
}

/// The pointer, once the seat has announced the capability.
struct Bound {
    pointer: WlPointer,
    cursor_shape: Option<WpCursorShapeDeviceV1>,
}

impl Pointer {
    /// Tries to bind `cursor-shape-v1`. Without it nothing here can set a shape, and
    /// the surface keeps whatever the pointer arrived with; `doctor` reports the global.
    pub fn new<D>(globals: &GlobalList, qh: &QueueHandle<D>) -> Self
    where
        D: Dispatch<WpCursorShapeManagerV1, GlobalData> + 'static,
    {
        Self {
            manager: CursorShapeManager::bind(globals, qh).ok(),
            pointer: None,
            cursor: Cursor::Shape(Shape::Default),
            themed: Themed::new(globals),
            scale: 1,
        }
    }

    /// A no-op if the pointer already exists.
    pub fn create<D>(&mut self, seat_state: &mut SeatState, seat: &WlSeat, qh: &QueueHandle<D>)
    where
        D: Dispatch<WlPointer, PointerData<()>>
            + Dispatch<WpCursorShapeDeviceV1, GlobalData>
            + PointerHandler
            + 'static,
    {
        if self.pointer.is_some() {
            return;
        }
        self.pointer = seat_state.get_pointer(qh, seat).ok().map(|pointer| Bound {
            cursor_shape: self
                .manager
                .as_ref()
                .map(|m| m.get_shape_device(&pointer, qh)),
            pointer,
        });
    }

    /// Let go of the pointer when the seat loses the capability, so [`create`](Self::create)
    /// makes a fresh one when it comes back. The compositor stops sending to the old
    /// one for good — across a suspend, say — and a host that kept it would never see
    /// the pointer again.
    pub fn release(&mut self) {
        if let Some(bound) = self.pointer.take() {
            if let Some(device) = bound.cursor_shape {
                device.destroy();
            }
            bound.pointer.release();
        }
    }

    /// The image to show from here on, sent right away if the pointer is over one of
    /// our surfaces. It can be set before the pointer exists — and before any enter —
    /// since [`on_event`](Self::on_event) re-sends it on each one.
    pub fn set_cursor(&mut self, cursor: impl Into<Cursor>) {
        let cursor = cursor.into();
        if cursor == self.cursor {
            return;
        }
        self.cursor = cursor;
        self.resend();
    }

    /// The buffer scale of the surface the pointer is over, which the theme's images
    /// are drawn at. Call it before [`on_event`](Self::on_event) with the scale of the
    /// surface an enter lands on, which then sends the image at that scale; a host that
    /// only shows shapes can skip it.
    pub fn set_scale(&mut self, scale: u32) {
        self.scale = scale.max(1);
    }

    /// Re-sends the image on every enter, which is what makes it stick: the compositor
    /// leaves it undefined each time the pointer enters one of our surfaces. Call it for
    /// every event of a [`PointerHandler::pointer_frame`]; anything else is ignored.
    pub fn on_event(&mut self, event: &PointerEvent) {
        if let PointerEventKind::Enter { serial } = event.kind {
            self.send(serial);
        }
    }

    /// `None` until [`create`](Self::create) has made one.
    fn wl(&self) -> Option<&WlPointer> {
        self.pointer.as_ref().map(|p| &p.pointer)
    }

    /// Sends the image now, if the pointer is over one of our surfaces. The compositor
    /// takes it only against the current enter serial; with the pointer elsewhere there
    /// is none to match, and the next enter sends it.
    fn resend(&mut self) {
        if let Some(serial) = self
            .wl()
            .and_then(|p| p.data::<PointerData<()>>())
            .and_then(PointerData::latest_enter_serial)
        {
            self.send(serial);
        }
    }

    fn send(&mut self, serial: u32) {
        match self.cursor {
            Cursor::Shape(shape) => self.send_shape(serial, shape),
            Cursor::ColorPicker => {
                if !self.send_image(serial, "color-picker") {
                    self.send_shape(serial, Shape::Crosshair);
                }
            }
        }
    }

    /// A no-op if the seat has no pointer, or if the compositor has no `cursor-shape-v1`.
    fn send_shape(&self, serial: u32, shape: Shape) {
        if let Some(device) = self.pointer.as_ref().and_then(|b| b.cursor_shape.as_ref()) {
            device.set_shape(serial, shape);
        }
    }

    /// The theme's image called `name`, if the seat has a pointer and the theme has it.
    fn send_image(&mut self, serial: u32, name: &str) -> bool {
        let (Some(bound), Some(themed)) = (self.pointer.as_ref(), self.themed.as_mut()) else {
            return false;
        };
        themed.show(&bound.pointer, serial, name, self.scale)
    }
}

/// The cursor theme, and the surface its images are attached to.
///
/// Its objects take no events worth handling — `wl_shm` lists its formats, the surface
/// reports the outputs it is on — so they are bound with a handler that drops them,
/// and the host needs no `Dispatch` for them.
struct Themed {
    conn: Connection,
    shm: WlShm,
    surface: WlSurface,
    /// `XCURSOR_THEME`, or the default theme.
    name: String,
    /// `XCURSOR_SIZE`, or 24: the size at scale 1.
    size: u32,
    /// Loaded per buffer scale, on first use.
    themes: Vec<(u32, CursorTheme)>,
    /// Images looked for and not found, so a miss isn't searched for again on each enter.
    missing: Vec<String>,
}

impl Themed {
    /// `None` without `wl_shm`, or without a `wl_compositor` recent enough to set a
    /// buffer scale and damage in buffer coordinates.
    fn new(globals: &GlobalList) -> Option<Self> {
        let registry = globals.registry();
        let conn = Connection::from_backend(registry.backend().upgrade()?);
        let bind = |interface: &'static wayland_client::backend::protocol::Interface,
                    min: u32,
                    max: u32| {
            let (name, version) = globals.contents().with_list(|list| {
                list.iter()
                    .find(|g| g.interface == interface.name && g.version >= min)
                    .map(|g| (g.name, g.version.min(max)))
            })?;
            conn.send_request(
                registry,
                wl_registry::Request::Bind {
                    name,
                    id: (interface, version),
                },
                Some(Arc::new(Ignore)),
            )
            .ok()
        };
        let shm = WlShm::from_id(&conn, bind(WlShm::interface(), 1, 1)?).ok()?;
        let compositor =
            WlCompositor::from_id(&conn, bind(WlCompositor::interface(), 4, 4)?).ok()?;
        let surface_id = conn
            .send_request(
                &compositor,
                wl_compositor::Request::CreateSurface {},
                Some(Arc::new(Ignore)),
            )
            .ok()?;
        let surface = WlSurface::from_id(&conn, surface_id).ok()?;
        Some(Self {
            conn,
            shm,
            surface,
            name: std::env::var("XCURSOR_THEME").unwrap_or_else(|_| "default".into()),
            size: std::env::var("XCURSOR_SIZE")
                .ok()
                .and_then(|s| s.parse().ok())
                .filter(|&s| s > 0)
                .unwrap_or(24),
            themes: Vec::new(),
            missing: Vec::new(),
        })
    }

    /// Attach the image `name` at `scale` and make it the pointer's cursor; `false` if
    /// the theme has no such image.
    fn show(&mut self, pointer: &WlPointer, serial: u32, name: &str, scale: u32) -> bool {
        if self.missing.iter().any(|m| m == name) {
            return false;
        }
        let Self {
            conn,
            shm,
            surface,
            name: theme_name,
            size,
            themes,
            missing,
        } = self;
        let theme = match themes.iter().position(|(s, _)| *s == scale) {
            Some(i) => &mut themes[i].1,
            None => {
                let Ok(theme) =
                    CursorTheme::load_from_name(conn, shm.clone(), theme_name, *size * scale)
                else {
                    return false;
                };
                themes.push((scale, theme));
                &mut themes.last_mut().expect("just pushed").1
            }
        };
        let Some(cursor) = theme.get_cursor(name) else {
            missing.push(name.to_owned());
            return false;
        };
        let image = &cursor[0];
        let (w, h) = image.dimensions();
        let (hx, hy) = image.hotspot();
        let scale = scale as i32;
        surface.set_buffer_scale(scale);
        surface.attach(Some(image), 0, 0);
        surface.damage_buffer(0, 0, w as i32, h as i32);
        surface.commit();
        pointer.set_cursor(serial, Some(surface), hx as i32 / scale, hy as i32 / scale);
        true
    }
}

/// Drops every event: see [`Themed`].
struct Ignore;

impl ObjectData for Ignore {
    fn event(
        self: Arc<Self>,
        _: &Backend,
        _: Message<ObjectId, OwnedFd>,
    ) -> Option<Arc<dyn ObjectData>> {
        None
    }

    fn destroyed(&self, _: ObjectId) {}
}
