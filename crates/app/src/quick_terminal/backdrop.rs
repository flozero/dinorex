//! What is under the panel: one window over each screen, that draws nothing. A click on it hides
//! the panel, and its size is the room on the screen, whatever comes or goes there.

use super::place::covering;
use super::{UNKNOWN, hide, measure, window_options};
use dinorex_ui::{QuickTerminal, Settings};
use gpui::layer_shell::KeyboardInteractivity;
use gpui::{
    App, Context, DisplayId, IntoElement, MouseDownEvent, Pixels, Render, Size, Styled, Window,
    WindowHandle, WindowKind, WindowOptions, div, prelude::*,
};

struct Backdrop;

impl Render for Backdrop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let hide = |_: &MouseDownEvent, _: &mut Window, cx: &mut App| hide(cx);
        div().size_full().on_any_mouse_down(hide)
    }
}

impl Backdrop {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_bounds(window, |_, _, cx| measure(cx))
            .detach();
        cx.observe_window_display(window, |_, _, cx| measure(cx))
            .detach();
        cx.observe_global_in::<Settings>(window, |_, window, cx| Self::take_clicks(window, cx))
            .detach();
        Self::take_clicks(window, cx);
        Self
    }

    /// When the panel must stay open, the clicks go to what is under it.
    fn take_clicks(window: &mut Window, cx: &App) {
        let hides = Settings::get(cx).quick_terminal.close_unfocused;
        window.set_input_region(if hides { None } else { Some(&[]) });
    }
}

#[derive(Default)]
pub struct Backdrops(Vec<(Option<DisplayId>, WindowHandle<Backdrop>)>);

impl Backdrops {
    /// It fails on a desktop without `layer-shell`. Open them before the panel, which must be over
    /// them. `display`: the screen of the panel, `None` when the compositor chooses it.
    pub fn open(
        settings: &QuickTerminal,
        display: Option<DisplayId>,
        cx: &mut App,
    ) -> gpui::Result<Self> {
        let mut backdrops = Self::default();
        let screens = cx.displays();
        if !settings.close_unfocused || screens.is_empty() {
            backdrops.add(display, cx)?;
        }
        for screen in screens.iter().filter(|_| settings.close_unfocused) {
            backdrops.add(Some(screen.id()), cx)?;
        }
        Ok(backdrops)
    }

    fn add(&mut self, display: Option<DisplayId>, cx: &mut App) -> gpui::Result<()> {
        let options = WindowOptions {
            kind: WindowKind::LayerShell(covering(KeyboardInteractivity::None)),
            focus: false,
            ..window_options(display)
        };
        let window =
            cx.open_window(options, |window, cx| cx.new(|cx| Backdrop::new(window, cx)))?;
        self.0.push((display, window));
        Ok(())
    }

    /// One for each screen that has none, such as a new one.
    pub fn follow_screens(&mut self, settings: &QuickTerminal, cx: &mut App) {
        let rooms = self.rooms(cx);
        if !settings.close_unfocused {
            return;
        }
        for screen in cx.displays() {
            if rooms
                .iter()
                .all(|(display, _)| *display != Some(screen.id()))
            {
                // The panel works without it.
                let _ = self.add(Some(screen.id()), cx);
            }
        }
    }

    /// The room on this screen, once the compositor has told it.
    pub fn room_on(&mut self, display: DisplayId, cx: &mut App) -> Option<Size<Pixels>> {
        let mut rooms = self.rooms(cx).into_iter();
        let (_, room) = rooms.find(|(other, _)| *other == Some(display))?;
        (room != UNKNOWN).then_some(room)
    }

    /// The screen of each one, and the room there. The ones that went with their screen are
    /// dropped.
    fn rooms(&mut self, cx: &mut App) -> Vec<(Option<DisplayId>, Size<Pixels>)> {
        let mut rooms = Vec::new();
        self.0.retain(|(display, window)| {
            let room = window.update(cx, |_, window, cx| {
                let shown_on = window.display(cx).map(|display| display.id());
                (display.or(shown_on), window.viewport_size())
            });
            let is_open = room.is_ok();
            rooms.extend(room);
            is_open
        });
        rooms
    }

    pub fn close(self, cx: &mut App) {
        for (_, window) in self.0 {
            // It fails only when it has closed too.
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
    }
}
