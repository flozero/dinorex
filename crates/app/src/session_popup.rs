//! The list of sessions that opens under the session button: filter, choose or create.

use crate::actions::Run;
use crate::workspace::Workspace;
use dinorex_ui::{
    Elevation, Icon, TextRole, Theme, Tooltip, Typography, fading_text, popup, text_field,
    text_width,
};
use gpui::{
    AnyElement, App, Context, Entity, KeyDownEvent, MouseButton, Pixels, ScrollHandle,
    SharedString, Subscription, Window, div, prelude::*, px,
};
use gpui_base::input::{InputEvent, InputState};
use rex_client::SessionId;

const RADIUS: Pixels = px(14.);
const PADDING: Pixels = px(6.);
/// From the side of a row to its check mark, and to its name.
const CHECK_X: Pixels = px(5.5);
const NAME_X: Pixels = px(29.);
const WIDEST: Pixels = px(360.);
/// What is left of the widest list for a name beside its shortcut.
const WIDEST_NAME: Pixels = px(260.);

pub struct SessionPopup {
    workspace: Entity<Workspace>,
    input: Entity<InputState>,
    selected: usize,
    scroll: ScrollHandle,
    _events: [Subscription; 2],
}

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Session {
        id: SessionId,
        name: SharedString,
    },
    /// Creates a session, with the typed name when there is one.
    New(Option<String>),
}

/// The sessions whose name has the typed text, then the line that creates one.
fn rows(sessions: impl Iterator<Item = (SessionId, String)>, typed: &str) -> Vec<Row> {
    let filter = typed.to_lowercase();
    let mut rows: Vec<Row> = sessions
        .filter(|(_, name)| name.to_lowercase().contains(&filter))
        .map(|(id, name)| Row::Session {
            id,
            name: name.into(),
        })
        .collect();
    rows.push(Row::New((!typed.is_empty()).then(|| typed.to_owned())));
    rows
}

impl SessionPopup {
    pub fn new(workspace: Entity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter or create…"));
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.selected = 0;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.choose(this.selected, window, cx),
            _ => {}
        });
        let changes = cx.observe(&workspace, |_, _, cx| cx.notify());
        // It is made while the workspace is being changed, so the workspace cannot be read yet.
        cx.defer_in(window, |this, _, cx| {
            let shown = this.workspace.read(cx).session_id().cloned();
            let is_shown =
                |row: &Row| matches!(row, Row::Session { id, .. } if Some(id) == shown.as_ref());
            this.selected = this.rows(cx).iter().position(is_shown).unwrap_or(0);
            cx.notify();
        });
        Self {
            workspace,
            input,
            selected: 0,
            scroll: ScrollHandle::new(),
            _events: [events, changes],
        }
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        let state = self.workspace.read(cx).core().read(cx).state();
        let sessions = state
            .sessions
            .iter()
            .map(|session| (session.id.clone(), session.label.clone()));
        rows(sessions, self.input.read(cx).value().trim())
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows(cx).into_iter().nth(index) else {
            return;
        };
        self.workspace.update(cx, |workspace, cx| {
            workspace.close_popup(window, cx);
            match row {
                Row::Session { id, .. } => workspace.show_session(&id, cx),
                Row::New(name) => workspace.new_session(name, cx),
            }
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.rows(cx).len();
        let shift = event.keystroke.modifiers.shift;
        match (event.keystroke.key.as_str(), shift) {
            ("escape", _) => self
                .workspace
                .update(cx, |workspace, cx| workspace.close_popup(window, cx)),
            ("down", _) | ("tab", false) => self.selected = (self.selected + 1) % count,
            ("up", _) | ("tab", true) => self.selected = (self.selected + count - 1) % count,
            _ => return,
        }
        self.scroll.scroll_to_item(self.selected);
        cx.stop_propagation();
        cx.notify();
    }

    fn row(&self, index: usize, row: &Row, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let surfaces = &Theme::get(cx).surfaces;
        let selected = self.selected == index;
        let (text, quiet) = match selected {
            true => (surfaces.on_selection, surfaces.on_selection),
            false => (surfaces.text, surfaces.text_secondary),
        };
        let (icon, name, shortcut) = match row {
            Row::Session { id, name } => {
                let shown = self.workspace.read(cx).session_id() == Some(id);
                let keys = (index < 9).then(|| format!("Ctrl+{}", index + 1).into());
                (shown.then_some(Icon::Check), name.clone(), keys)
            }
            Row::New(None) => {
                let keys = crate::actions::shortcut("session.new");
                (Some(Icon::SessionPlus), "New Session".into(), keys)
            }
            Row::New(Some(name)) => {
                let title = format!("Create “{name}”").into();
                (Some(Icon::SessionPlus), title, None)
            }
        };
        let is_cut = text_width(&name, TextRole::Row, window) > WIDEST_NAME;
        let full_name = Tooltip::new(name.clone()).build();
        div()
            .id(index)
            .when(is_cut, |row| row.tooltip(full_name))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .h(px(28.))
            .pl(NAME_X)
            .pr(px(10.))
            .rounded(px(8.))
            .text_role(TextRole::Row)
            .text_color(text)
            .when(selected, |row| row.bg(surfaces.selection))
            // A move, not a hover: the list that scrolls under a still pointer selects nothing.
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.selected != index {
                    this.selected = index;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| this.choose(index, window, cx)),
            )
            .children(icon.map(|icon| {
                div()
                    .absolute()
                    .left(CHECK_X)
                    .child(icon.view(px(13.)).text_color(text))
            }))
            .child(div().flex_1().min_w_0().child(fading_text(name)))
            .children(shortcut.map(|keys: SharedString| {
                div()
                    .flex_none()
                    .text_role(TextRole::Shortcut)
                    .text_color(quiet)
                    .child(keys)
            }))
            .into_any_element()
    }
}

/// Ctrl+1 to 9 while the list is open.
pub fn choose(
    workspace: &mut Workspace,
    number: usize,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    use crate::workspace::Popup;
    let Some(Popup::Sessions(popup)) = workspace.popup().map(|open| open.popup.clone()) else {
        return;
    };
    // The popup changes the workspace, which is busy until this event is over.
    window.defer(cx, move |window, cx| {
        popup.update(cx, |popup, cx| {
            let row = popup.rows(cx).into_iter().nth(number - 1);
            if matches!(row, Some(Row::Session { .. })) {
                popup.choose(number - 1, window, cx);
            }
        });
    });
}

impl Render for SessionPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows(cx);
        let (new, sessions) = rows
            .split_last()
            .expect("the line that creates is always there");
        let list: Vec<_> = sessions
            .iter()
            .enumerate()
            .map(|(index, row)| self.row(index, row, window, cx))
            .collect();
        let new = self.row(sessions.len(), new, window, cx);
        let field = text_field(&self.input, cx);
        let surfaces = &Theme::get(cx).surfaces;
        let line = div()
            .flex_none()
            .h(px(1.))
            .mx(px(8.))
            .my(px(4.))
            .bg(surfaces.popup_divider);

        popup(Elevation::Popup, window, cx)
            .id("sessions")
            .occlude()
            .flex()
            .flex_col()
            .rounded(RADIUS)
            .min_w(px(190.))
            .max_w(WIDEST)
            .max_h(crate::window_frame::content_size(window).height * 0.7)
            .p(PADDING)
            .capture_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, run: &Run, window, cx| {
                // The shortcut that opens the list closes it. The others wait.
                if run.0 == "session.change" {
                    this.workspace
                        .update(cx, |workspace, cx| workspace.close_popup(window, cx));
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.5))
                    .h(px(26.))
                    .pl(CHECK_X)
                    .pr(px(9.))
                    .mb(px(4.))
                    .rounded(px(8.))
                    .bg(surfaces.popup_field)
                    .text_role(TextRole::Row)
                    .child(
                        Icon::Search
                            .view(px(13.))
                            .text_color(surfaces.text_secondary),
                    )
                    .child(div().flex_1().min_w_0().child(field)),
            )
            .children((!sessions.is_empty()).then(|| {
                div()
                    .id("session-list")
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(list)
            }))
            .children((!sessions.is_empty()).then_some(line))
            .child(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(typed: &str) -> Vec<Row> {
        let sessions = ["api", "Web"].map(|name| (SessionId::new(name), name.to_owned()));
        rows(sessions.into_iter(), typed)
    }

    #[test]
    fn typing_filters_and_offers_to_create() {
        assert_eq!(found("").len(), 3);
        assert_eq!(found("").last(), Some(&Row::New(None)));
        assert_eq!(found("we").len(), 2);
        assert_eq!(found("docs"), [Row::New(Some("docs".into()))]);
    }
}
