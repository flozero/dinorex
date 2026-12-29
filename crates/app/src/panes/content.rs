//! What a pane shows under its header, and what the terminal view can count on.
//!
//! - [`content`] is called once in the life of a pane. The view stays while the pane moves, is
//!   zoomed, or closes, and while another tab is on screen.
//! - **Its size is the size of its bounds, at the first layout and after.** A motion changes it
//!   once at most: at the start when the pane grows, at the end when it shrinks. A new pane has
//!   its last size from its first frame. So: ask for a new grid whenever the bounds change size,
//!   and never look at the motion. The frame around cuts what is over.
//! - While the user drags a divider or an edge of the window, the size changes at each frame.
//! - [`PaneState`] says the rest. Observe it.
//! - The press that gives the focus to a pane never arrives here, but the release after it does.
//! - Opacity is applied from the outside. The view is cached: it draws again when it is notified,
//!   and when it moves.

use dinorex_ui::{TextRole, Theme, Typography};
use gpui::{AnyView, App, AppContext, Context, Entity, Window, canvas, div, prelude::*};
use rex_client::{BlockId, SessionId};

#[derive(Clone, Debug, PartialEq)]
pub struct PaneState {
    pub session: SessionId,
    /// It can be a pending id, and then becomes the server's. Both work in `rex_client`.
    pub block: BlockId,
    /// Whether it is the focused pane of its tab. The window can still be inactive.
    pub focused: bool,
    /// The frame around the pane is on its way to another place: hide the scrollbar.
    pub moving: bool,
}

/// Part 3b draws the terminal of the block here.
pub fn content(state: &Entity<PaneState>, cx: &mut App) -> AnyView {
    let state = state.clone();
    cx.new(|cx| {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Placeholder
    })
    .into()
}

/// The size of the terminal to come, to see that it does not change during a motion.
struct Placeholder;

impl Render for Placeholder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let color = Theme::get(cx).palette.content_tertiary;
        div()
            .relative()
            .size_full()
            .text_role(TextRole::Caption)
            .text_color(color)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        let size = bounds.size;
                        let text = format!("{} × {}", size.width, size.height);
                        let style = window.text_style();
                        let font_size = style.font_size.to_pixels(window.rem_size());
                        let runs = [style.to_run(text.len())];
                        let line =
                            window
                                .text_system()
                                .shape_line(text.into(), font_size, &runs, None);
                        let origin = bounds.center() - gpui::point(line.width() / 2., font_size);
                        let height = window.line_height();
                        // Only a placeholder: nothing to do if it is not drawn.
                        let _ = line.paint(origin, height, gpui::TextAlign::Left, None, window, cx);
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}
