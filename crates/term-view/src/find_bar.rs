//! The find bar: its field, its buttons, and what it asks the terminal.

use dinorex_term::{Frame, Toward};
use dinorex_ui::{
    Icon, Motion, Settings, TextRole, Theme, Tooltip, Typography, hairline, icon_button, text_field,
};
use gpui::{
    AnyElement, App, Bounds, Context, ElementId, Entity, Focusable, Global, IntoElement, Pixels,
    SharedString, Subscription, Window, div, point, prelude::*, px, size,
};
use gpui_base::input::{InputEvent, InputState};
use gpui_base::motion::{Presence, transition};

use crate::view::{TerminalEvent, TerminalView};

const WIDTH: Pixels = px(304.0);
const HEIGHT: Pixels = px(37.0);
/// From the top and the right of the pane.
const TOP: Pixels = px(5.0);
const RIGHT: Pixels = px(10.0);
/// Between the match and the bar when it moved under it.
const UNDER_MATCH: Pixels = px(4.0);
/// What is left of the text that was not found.
pub const FOUND_DIM: f32 = 0.5;

/// The last search of any terminal, for the next one.
#[derive(Default)]
struct LastSearch(SharedString);

impl Global for LastSearch {}

/// What the tooltips of the bar say. The app knows the shortcuts.
#[derive(Clone, Default)]
pub struct FindShortcuts {
    pub next: Option<SharedString>,
    pub previous: Option<SharedString>,
}

impl Global for FindShortcuts {}

pub struct FindBar {
    field: Entity<InputState>,
    /// False while it fades out.
    is_open: bool,
    /// Where Enter goes. Only copy mode can start downwards.
    toward: Toward,
    _events: Subscription,
}

/// What the app calls.
impl TerminalView {
    /// Opens the find bar with the selected text, or with the last search. If it is open, it gets
    /// the keyboard.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_selection() {
            self.show_find_bar(window, cx);
            self.find_selection(window, cx);
        }
        self.open_find_bar(Toward::Older, window, cx);
    }

    /// Looks for the selected text, and leaves the keyboard where it is.
    pub fn use_selection_for_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_selection() {
            self.show_find_bar(window, cx);
            self.find_selection(window, cx);
        }
    }

    /// Goes to the match above, and around the top. Without a find bar it opens one.
    pub fn find_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_toward(Toward::Older, window, cx);
    }

    /// Goes to the match below.
    pub fn find_previous(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_toward(Toward::Newer, window, cx);
    }

    /// Ends the search. The keyboard goes back to the terminal if the bar had it.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = self.find_bar.as_mut().filter(|bar| bar.is_open) else {
            return;
        };
        bar.is_open = false;
        if self.is_typing_search(window, cx) {
            self.focus(window, cx);
        }
        self.terminal.search("");
        cx.notify();
    }

    pub fn is_finding(&self) -> bool {
        self.find_bar.as_ref().is_some_and(|bar| bar.is_open)
    }
}

impl TerminalView {
    pub(crate) fn is_typing_search(&self, window: &Window, cx: &App) -> bool {
        let field = self.find_bar.as_ref().map(|bar| bar.field.focus_handle(cx));
        field.is_some_and(|field| field.is_focused(window))
    }

    fn find_toward(&mut self, toward: Toward, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_finding() {
            self.terminal.go_to_match(toward);
        } else {
            self.open_find_bar(toward, window, cx);
        }
    }

    /// Opens the bar with the last search, and gives it the keyboard.
    pub(crate) fn open_find_bar(
        &mut self,
        toward: Toward,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_last_search(window, cx);
        let bar = self.show_find_bar(window, cx);
        bar.toward = toward;
        bar.field.clone().update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }

    /// Does nothing if the bar is open.
    pub(crate) fn show_last_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_finding() {
            self.show_find_bar(window, cx);
            let last = cx.default_global::<LastSearch>().0.clone();
            self.set_search(last, window, cx);
        }
    }

    /// Opens the bar, empty if it is a new one.
    fn show_find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> &mut FindBar {
        cx.notify();
        let bar = self
            .find_bar
            .get_or_insert_with(|| FindBar::new(window, cx));
        bar.is_open = true;
        bar
    }

    /// The terminal has the text of the selection.
    fn find_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.terminal.selected_text();
        cx.spawn_in(window, async move |view, cx| {
            // The field has one line, and so does a match.
            let text = text.await.filter(|text| !text.contains('\n'));
            let _ = view.update_in(cx, |view, window, cx| {
                let last = || cx.default_global::<LastSearch>().0.clone();
                let text = text.map_or_else(last, Into::into);
                view.set_search(text, window, cx);
            });
        })
        .detach();
    }

    /// Writes this text in the field, selected, and looks for it.
    fn set_search(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bar) = &self.find_bar else {
            return;
        };
        bar.field.update(cx, |field, cx| {
            field.set_value(text.clone(), window, cx);
            field.select_all(window, cx);
        });
        self.search(text, cx);
    }

    fn search(&self, text: SharedString, cx: &mut Context<Self>) {
        self.terminal.search(text.as_str());
        if !text.is_empty() {
            cx.set_global(LastSearch(text));
        }
    }

    /// Tells a new stream of the block what is searched.
    pub(crate) fn search_again(&self, cx: &App) {
        if let Some(bar) = self.find_bar.as_ref().filter(|bar| bar.is_open) {
            self.terminal.search(bar.field.read(cx).value().as_str());
        }
    }

    fn field_event(
        &mut self,
        field: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => self.search(field.read(cx).value(), cx),
            InputEvent::PressEnter { shift, .. } => {
                let toward = self.find_bar.as_ref().map(|bar| bar.toward);
                let toward = toward.unwrap_or(Toward::Older);
                let toward = if *shift { toward.opposite() } else { toward };
                self.terminal.go_to_match(toward);
                if self.is_copying() {
                    // Its keys go on from the match.
                    self.focus(window, cx);
                }
            }
            _ => {}
        }
    }

    /// Where Enter goes, and `n` in copy mode.
    pub(crate) fn find_direction(&self) -> Toward {
        self.find_bar
            .as_ref()
            .map_or(Toward::Older, |bar| bar.toward)
    }

    pub(crate) fn render_find_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let bar = self.find_bar.as_ref()?;
        let (is_open, field) = (bar.is_open, bar.field.clone());
        let style = Settings::get(cx).animation;
        let motion = if is_open {
            Motion::PopupIn
        } else {
            Motion::PopupOut
        };
        let view = cx.entity_id();
        let presence = Presence::new(format!("find-bar-{view}"), is_open)
            .transition(motion.transition(style))
            .sample(window, cx);
        if !presence.should_render() {
            self.find_bar = None;
            return None;
        }
        let top = transition(
            format!("find-bar-top-{view}"),
            self.find_bar_top(),
            Motion::FindBar.transition(style),
            window,
            cx,
        );

        let is_empty = field.read(cx).value().is_empty();
        let count = self.frame.found.as_ref().filter(|_| !is_empty);
        let has_match = count.is_some_and(|found| found.total > 0);
        let count = count.map(|found| match found.current {
            Some(current) => format!("{current}/{}", found.total),
            None => found.total.to_string(),
        });
        let surfaces = Theme::get(cx).surfaces.clone();
        let shortcuts = cx.try_global::<FindShortcuts>().cloned();
        let FindShortcuts { next, previous } = shortcuts.unwrap_or_default();
        let next = Tooltip::new("Find Next").shortcut(next);
        let previous = Tooltip::new("Find Previous").shortcut(previous);
        let arrow = |id: &'static str, icon, tooltip: Tooltip, toward| {
            icon_button(id, icon)
                .pane_header()
                .disabled(!has_match)
                .tooltip(tooltip)
                .on_click(cx.listener(move |view, _, _, _| view.terminal.go_to_match(toward)))
        };
        let up = arrow("up", Icon::ChevronUp, next, Toward::Older);
        let down = arrow("down", Icon::ChevronDown, previous, Toward::Newer);
        let close = icon_button("close", Icon::Close)
            .pane_header()
            .tooltip(Tooltip::new("Close").shortcut(Some("Esc".into())))
            .on_click(cx.listener(|view, _, window, cx| view.close_find(window, cx)));

        let bar = div()
            .id(ElementId::from(("find-bar", view)))
            .absolute()
            .top(top)
            .right(RIGHT)
            .w(WIDTH)
            .max_w(self.mouse.pane.size.width - RIGHT * 2.0)
            .h(HEIGHT)
            .pl(px(12.0))
            .pr(px(7.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .rounded_full()
            .bg(surfaces.find_bar)
            .border(hairline(window))
            .border_color(surfaces.find_bar_edge)
            .opacity(presence.progress)
            .text_color(surfaces.text)
            .text_role(TextRole::Row)
            .occlude()
            .cursor_default()
            .on_any_mouse_down(cx.listener(|_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(TerminalEvent::Focused);
            }))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    view.close_find(window, cx);
                }
            }))
            .child(div().flex_1().min_w_0().child(text_field(&field, cx)))
            .children(count.map(|count| {
                div()
                    .flex_none()
                    .text_color(surfaces.text_secondary)
                    .child(count)
            }))
            .child(
                div()
                    .flex_none()
                    .mx(px(4.0))
                    .w(hairline(window))
                    .h(px(18.0))
                    .bg(surfaces.find_bar_edge),
            )
            .child(up)
            .child(down)
            .child(close);
        Some(bar.into_any_element())
    }

    /// The bar goes under the match when it would cover it. It only looks at its first place, so
    /// it does not move back and forth.
    pub(crate) fn find_bar_top(&self) -> Pixels {
        let pane = self.mouse.pane;
        let place = Bounds {
            origin: pane.top_right() + point(-RIGHT - WIDTH, TOP),
            size: size(WIDTH, HEIGHT),
        };
        let Some(found) = self.current_match(&self.frame) else {
            return TOP;
        };
        let under = found.bottom() + UNDER_MATCH - pane.top();
        let fits = under + HEIGHT <= pane.size.height;
        if found.intersects(&place) && fits {
            under
        } else {
            TOP
        }
    }

    fn current_match(&self, frame: &Frame) -> Option<Bounds<Pixels>> {
        let grid = self.grid?.scrolled(frame.scroll);
        for (row, line) in frame.lines.iter().enumerate() {
            if let Some(found) = line.matches.iter().find(|found| found.current) {
                return Some(grid.cells(&found.columns, row as i32));
            }
        }
        None
    }
}

impl FindBar {
    fn new(window: &mut Window, cx: &mut Context<TerminalView>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
        FindBar {
            _events: cx.subscribe_in(&field, window, TerminalView::field_event),
            field,
            is_open: false,
            toward: Toward::Older,
        }
    }
}
