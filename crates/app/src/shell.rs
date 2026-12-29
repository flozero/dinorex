//! The main window: the bar, and the workspace under it.

use crate::window_frame::{FLOATING_INSET, window_frame};
use crate::{empty_state::empty_state, toolbar::Toolbar};
use dinorex_ui::{Metrics, Theme, follow_system_appearance};
use gpui::{
    App, Bounds, Context, Entity, IntoElement, ParentElement, Render, Styled, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowOptions, div, prelude::*,
    px, size,
};

pub fn open(cx: &mut App) {
    let shadow = FLOATING_INSET * 2.;
    let bounds = Bounds::centered(None, size(px(1060.) + shadow, px(650.) + shadow), cx);
    let options = WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(480.), px(480.))),
        app_id: Some("dinorex".into()),
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        window.set_window_title("dinorex");
        follow_system_appearance(window);
        cx.new(Shell::new)
    })
    .expect("the main window opens");
}

pub struct Shell {
    toolbar: Entity<Toolbar>,
}

impl Shell {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            toolbar: cx.new(|_| Toolbar::default()),
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let metrics = Metrics::get(cx);
        let surfaces = &Theme::get(cx).surfaces;

        // Part 4 puts the panes here. Until then there is one empty pane.
        let workspace = div()
            .flex_1()
            .min_h_0()
            .px(metrics.pane_margin)
            .pb(metrics.pane_margin)
            .child(
                div()
                    .size_full()
                    .rounded(metrics.pane_radius)
                    .overflow_hidden()
                    .bg(surfaces.pane)
                    .child(empty_state(cx)),
            );
        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.toolbar.clone())
            .child(workspace);
        window_frame(content, window, cx)
    }
}
