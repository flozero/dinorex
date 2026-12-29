//! HERDR (dinorex): the Wayland side of `Window::start_window_drag`, a drag of the data device
//! with a type of data that only this app accepts.

use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::os::fd::AsFd as _;
use std::os::unix::fs::OpenOptionsExt as _;

use gpui::{
    DragPicture, MouseButton, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput,
    Point,
};
use wayland_client::Proxy as _;
use wayland_client::protocol::{
    wl_data_device_manager::DndAction, wl_data_offer::WlDataOffer, wl_data_source::WlDataSource,
    wl_shm, wl_surface::WlSurface,
};
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;

use super::client::{
    DataSourceKind, Globals, WaylandClientStatePtr, get_window,
};
use super::serial::SerialKind;
use super::window::WaylandWindowStatePtr;

/// With the process id, so that another instance of the app does not accept it.
pub(super) fn mime_type() -> String {
    format!("application/x-gpui-window-drag-{}", std::process::id())
}

pub(super) struct WindowDrag {
    source: WlDataSource,
    from: WaylandWindowStatePtr,
    /// The window of ours under the pointer.
    over: Option<Over>,
    /// Goes away with the drag.
    _icon: Option<Icon>,
}

struct Over {
    window: WaylandWindowStatePtr,
    offer: WlDataOffer,
    position: Point<Pixels>,
}

impl WaylandClientStatePtr {
    pub fn start_window_drag(&self, surface: &WlSurface, picture: Option<DragPicture>) -> bool {
        let client = self.get_client();
        let mut state = client.borrow_mut();
        let Some(from) = get_window(&mut state, &surface.id()) else {
            return false;
        };
        let globals = &state.globals;
        let (Some(manager), Some(device)) = (&globals.data_device_manager, &state.data_device)
        else {
            return false;
        };
        let source = manager.create_data_source(&globals.qh, DataSourceKind::Window);
        source.offer(mime_type());
        source.set_actions(DndAction::Move);
        let icon = picture.as_ref().map(|_| Icon::new(globals));
        let serial = state.serial_tracker.get(SerialKind::MousePress);
        let icon_surface = icon.as_ref().map(|icon| &icon.surface);
        device.start_drag(Some(&source), surface, icon_surface, serial.as_raw());
        if let (Some(icon), Some(picture)) = (&icon, &picture)
            && let Err(error) = icon.draw(picture, globals)
        {
            log::warn!("no picture for the drag: {error}");
        }
        state.window_drag = Some(WindowDrag {
            source,
            from,
            over: None,
            _icon: icon,
        });
        true
    }
}

type Input = Option<(WaylandWindowStatePtr, PlatformInput)>;

impl WindowDrag {
    pub fn enter(
        &mut self,
        window: WaylandWindowStatePtr,
        offer: WlDataOffer,
        serial: u32,
        position: Point<Pixels>,
    ) {
        offer.accept(serial, Some(mime_type()));
        offer.set_actions(DndAction::Move, DndAction::Move);
        self.over = Some(Over {
            window,
            offer,
            position,
        });
    }

    pub fn move_to(&mut self, position: Point<Pixels>, modifiers: gpui::Modifiers) -> Input {
        let over = self.over.as_mut()?;
        over.position = position;
        let input = MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers,
        };
        Some((over.window.clone(), PlatformInput::MouseMove(input)))
    }

    pub fn leave(&mut self, modifiers: gpui::Modifiers) -> Input {
        let over = self.over.take()?;
        over.offer.destroy();
        let input = MouseExitEvent {
            position: over.position,
            pressed_button: Some(MouseButton::Left),
            modifiers,
        };
        Some((over.window, PlatformInput::MouseExited(input)))
    }

    pub fn release(&mut self, modifiers: gpui::Modifiers) -> Input {
        let over = self.over.take()?;
        over.offer.finish();
        over.offer.destroy();
        let input = MouseUpEvent {
            button: MouseButton::Left,
            position: over.position,
            modifiers,
            click_count: 1,
        };
        Some((over.window, PlatformInput::MouseUp(input)))
    }

    /// The window where the drag started.
    pub fn end(self) -> WaylandWindowStatePtr {
        self.source.destroy();
        self.from
    }
}

/// The surface that the compositor draws at the pointer.
struct Icon {
    surface: WlSurface,
    viewport: Option<WpViewport>,
}

impl Icon {
    fn new(globals: &Globals) -> Self {
        let surface = globals.compositor.create_surface(&globals.qh, ());
        let viewporter = globals.viewporter.as_ref();
        let viewport = viewporter.map(|it| it.get_viewport(&surface, &globals.qh, ()));
        Self { surface, viewport }
    }

    /// Only once the surface has its role, from `start_drag`.
    fn draw(&self, picture: &DragPicture, globals: &Globals) -> std::io::Result<()> {
        let (width, height) = (picture.width as i32, picture.height as i32);
        let mut file = unnamed_file()?;
        file.write_all(&picture.pixels)?;
        let length = picture.pixels.len() as i32;
        let pool = globals
            .shm
            .create_pool(file.as_fd(), length, &globals.qh, ());
        let format = wl_shm::Format::Argb8888;
        let buffer = pool.create_buffer(0, width, height, width * 4, format, &globals.qh, ());
        pool.destroy();
        if let Some(viewport) = &self.viewport {
            let size = picture.bounds.size;
            let whole = |length: Pixels| (length.as_f32().round() as i32).max(1);
            viewport.set_destination(whole(size.width), whole(size.height));
        }
        let origin = picture.bounds.origin;
        let (x, y) = (origin.x.as_f32() as i32, origin.y.as_f32() as i32);
        // Version 5 of the surface refuses a place in `attach`.
        if self.surface.version() >= 5 {
            self.surface.attach(Some(&buffer), 0, 0);
            self.surface.offset(x, y);
        } else {
            self.surface.attach(Some(&buffer), x, y);
        }
        self.surface.damage_buffer(0, 0, width, height);
        self.surface.commit();
        Ok(())
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
        self.surface.destroy();
    }
}

fn unnamed_file() -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    options.custom_flags(libc::O_TMPFILE | libc::O_CLOEXEC);
    options.open("/dev/shm")
}
