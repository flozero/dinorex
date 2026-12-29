//! The bar at the top: tabs on the left, buttons on the right. It moves the window.

use dinorex_ui::{Icon, Metrics, Tooltip, icon_button};
use gpui::{
    ClickEvent, Context, Div, IntoElement, MouseButton, ParentElement, Render, Styled, Window, div,
    prelude::*,
};

/// Opacity of the bar while another window is active.
const BACKGROUND_OPACITY: f32 = 0.5;

#[derive(Default)]
pub struct Toolbar {
    /// The bar is held, and the window follows the pointer's next move.
    /// Moving at once would hide the double click.
    held: bool,
}

/// Disabled until the parts they open exist.
fn buttons() -> Div {
    div()
        .flex()
        .flex_none()
        .child(
            icon_button("activity", Icon::Activity)
                .disabled(true)
                .tooltip(Tooltip::new("Activity")),
        )
        .child(
            icon_button("palette", Icon::Command)
                .disabled(true)
                .tooltip(Tooltip::new("Command Palette")),
        )
        .child(
            icon_button("new-tab", Icon::Plus)
                .disabled(true)
                .tooltip(Tooltip::new("New Tab")),
        )
}

impl Render for Toolbar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = Metrics::get(cx);
        // Part 5 puts the session button and the tabs here.
        let tabs = div().flex_1().min_w_0();

        div()
            .id("toolbar")
            .flex()
            .flex_none()
            .items_center()
            .h(metrics.bar_height)
            .px(metrics.bar_inset)
            .when(!window.is_window_active(), |bar| {
                bar.opacity(BACKGROUND_OPACITY)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.held = true),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.held = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.held = false),
            )
            .on_mouse_move(cx.listener(|this, _, window, _| {
                if std::mem::take(&mut this.held) {
                    window.start_window_move();
                }
            }))
            .on_click(|event: &ClickEvent, window, _| {
                if event.click_count() == 2 {
                    window.zoom_window();
                }
            })
            .child(tabs)
            .child(buttons())
    }
}
