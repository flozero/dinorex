//! The question before closing: a card that points at the button of the pane or the tab.

use crate::core::Concern;
use crate::workspace::{Closing, Workspace};
use dinorex_ui::{
    Icon, PillKind, Target, TextRole, Theme, Typography, callout, fading_text, pill_button,
};
use gpui::{
    Context, Entity, FocusHandle, KeyDownEvent, Pixels, Window, div, prelude::*, px, relative,
};

const WIDTH: Pixels = px(222.);
/// The panes it names. It only counts the others.
const MOST: usize = 3;

pub struct CloseCard {
    workspace: Entity<Workspace>,
    closing: Closing,
    concerns: Vec<Concern>,
    target: Target,
    focus: FocusHandle,
    /// It has been on screen in full, and has the keyboard.
    visible: bool,
    /// From 0 to 1 while it opens, set by the window.
    pub shown: f32,
}

impl CloseCard {
    pub fn new(
        workspace: Entity<Workspace>,
        closing: Closing,
        concerns: Vec<Concern>,
        target: Target,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            workspace,
            closing,
            concerns,
            target,
            focus: cx.focus_handle(),
            visible: false,
            shown: 0.,
        }
    }

    pub fn closing(&self) -> &Closing {
        &self.closing
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// The keys typed before the user can see the question are for the terminal.
    fn take_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.workspace.read(cx).close_card();
        if open.is_some_and(|card| card == cx.entity()) {
            self.visible = true;
            self.focus.focus(window, cx);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.cancel(window, cx),
            "enter" => self.confirm(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn cancel(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace
            .update(cx, |workspace, cx| workspace.close_popup(window, cx));
    }

    fn confirm(&self, window: &mut Window, cx: &mut Context<Self>) {
        let closing = self.closing.clone();
        self.workspace.update(cx, |workspace, cx| {
            workspace.close_popup(window, cx);
            workspace.close(closing, cx);
        });
    }

    /// Goes to the pane instead of closing it.
    fn go_to(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let concern = self.concerns[index].clone();
        self.workspace.update(cx, |workspace, cx| {
            workspace.close_popup(window, cx);
            workspace.go_to_pane(&concern.session, &concern.block, cx);
        });
    }

    fn row(
        &self,
        index: usize,
        concern: &Concern,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let surfaces = &Theme::get(cx).surfaces;
        let (color, hover) = (surfaces.text_secondary, surfaces.text);
        div()
            .id(index)
            .flex()
            .items_center()
            .gap(px(4.))
            .max_w_full()
            .text_role(TextRole::CardText)
            .text_color(color)
            .hover(move |row| row.text_color(hover))
            .child(concern.tile.glyph.view(px(14.)).text_color(color))
            .child(div().min_w_0().child(fading_text(concern.text.clone())))
            .child(Icon::GoToFilled.view(px(13.)).text_color(color))
            .on_click(cx.listener(move |this, _, window, cx| this.go_to(index, window, cx)))
    }
}

impl Render for CloseCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.shown >= 1. && !self.visible {
            cx.defer_in(window, Self::take_keyboard);
        }
        let surfaces = Theme::get(cx).surfaces.clone();
        let name = self.closing.name();
        let this = match name.starts_with(char::is_numeric) {
            true => "these",
            false => "this",
        };
        let question = format!("Close {this} {}?", name.to_lowercase());
        let more = self.concerns.len().saturating_sub(MOST);
        let shown: Vec<_> = self.concerns.iter().take(MOST).cloned().collect();
        let rows: Vec<_> = shown
            .iter()
            .enumerate()
            .map(|(index, concern)| self.row(index, concern, cx))
            .collect();
        let more = (more > 0).then(|| {
            div()
                .text_role(TextRole::CardText)
                .text_color(surfaces.text_secondary)
                .child(format!("and {more} more"))
        });
        let button = |id, label: String, kind| pill_button(id, label, kind, cx).flex_1();
        let cancel = button("cancel", "Cancel".to_owned(), PillKind::Quiet);
        let close = button("close", format!("Close {name}"), PillKind::Danger);
        let card = div()
            .id("close-card")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .w(WIDTH)
            .p(px(10.))
            .text_color(surfaces.text)
            .child(
                div()
                    .text_role(TextRole::CardTitle)
                    .line_height(relative(1.25))
                    .child(question),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .w_full()
                    .mt(px(5.))
                    .mb(px(11.))
                    .children(rows)
                    .children(more),
            )
            .child(
                div()
                    .flex()
                    .w_full()
                    .gap(px(6.))
                    .child(
                        cancel.on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
                    )
                    .child(
                        close.on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
                    ),
            );
        callout(card, &self.target, self.shown)
    }
}
