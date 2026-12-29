//! The panes of the tab on screen, in the simplest way that is right.
//!
//! This is the place where two later parts plug in:
//!
//! - Part 4 replaces [`panes`]: headers, dividers, floating panes, animations. It gets the
//!   window of the session as the server describes it.
//! - Part 3b replaces [`content`]: the terminal of one block.

use crate::workspace::Workspace;
use dinorex_ui::{Metrics, TextRole, Theme, Typography, fading_text, tile_deck};
use gpui::{
    AnyElement, App, Bounds, Entity, MouseButton, Pixels, Size, div, point, prelude::*, px, size,
};
use rex_client::{Block, BlockId, Content, Direction, Node, SessionId, Window};

const HEADER: Pixels = px(28.);
/// Room for the button that opens a folded sidebar, over the first header.
pub const FOLDED_BUTTON_ROOM: Pixels = px(34.);

/// The panes of `tab`, in an area of this size. `inset` is the room to leave at the start of the
/// first header.
pub fn panes(
    workspace: &Entity<Workspace>,
    session: &SessionId,
    tab: &Window,
    area: Size<Pixels>,
    inset: Pixels,
    cx: &App,
) -> AnyElement {
    let gap = Metrics::get(cx).pane_gap;
    let places = match (
        &tab.zoomed_block,
        tab.tiled().and_then(|layer| layer.layout.as_ref()),
    ) {
        (Some(block), _) => vec![(block.clone(), Bounds::new(point(px(0.), px(0.)), area))],
        (None, Some(layout)) => places(layout, Bounds::new(point(px(0.), px(0.)), area), gap),
        (None, None) => Vec::new(),
    };
    let views = places.into_iter().filter_map(|(id, bounds)| {
        let block = tab.block(&id)?;
        let focused = tab.focused_block.as_ref() == Some(&id);
        let is_first = bounds.origin == point(px(0.), px(0.));
        let inset = if is_first { inset } else { px(0.) };
        let view = pane(workspace, session, block, focused, inset, cx);
        let place = div()
            .absolute()
            .left(bounds.origin.x)
            .top(bounds.origin.y)
            .w(bounds.size.width)
            .h(bounds.size.height);
        Some(place.child(view))
    });
    div()
        .relative()
        .size_full()
        .children(views)
        .into_any_element()
}

/// Shares the area between the two parts of each split.
fn places(node: &Node, area: Bounds<Pixels>, gap: Pixels) -> Vec<(BlockId, Bounds<Pixels>)> {
    let split = match &node.content {
        Content::Block(block) => return vec![(block.clone(), area)],
        Content::Split(split) => split,
    };
    let ratio = split.ratio as f32;
    let (before, after) = match split.direction {
        Direction::Horizontal => {
            let width = ((area.size.width - gap) * ratio).round();
            let rest = area.size.width - gap - width;
            (
                Bounds::new(area.origin, size(width, area.size.height)),
                Bounds::new(
                    area.origin + point(width + gap, px(0.)),
                    size(rest, area.size.height),
                ),
            )
        }
        Direction::Vertical => {
            let height = ((area.size.height - gap) * ratio).round();
            let rest = area.size.height - gap - height;
            (
                Bounds::new(area.origin, size(area.size.width, height)),
                Bounds::new(
                    area.origin + point(px(0.), height + gap),
                    size(area.size.width, rest),
                ),
            )
        }
    };
    let mut found = places(&split.before, before, gap);
    found.extend(places(&split.after, after, gap));
    found
}

fn pane(
    workspace: &Entity<Workspace>,
    session: &SessionId,
    block: &Block,
    focused: bool,
    inset: Pixels,
    cx: &App,
) -> impl IntoElement + use<> {
    let core = workspace.read(cx).core().read(cx);
    let title = core.block_title(block);
    let tile = core.block_tile(block);
    let Theme {
        surfaces, palette, ..
    } = Theme::get(cx);
    let metrics = Metrics::get(cx);
    let (fill, border, text) = match focused {
        true => (surfaces.pane, surfaces.pane, palette.content),
        false => (
            surfaces.pane_inactive,
            surfaces.pane_inactive_border,
            palette.content_secondary,
        ),
    };
    let text_view = fading_text(title.text);
    let text_view = match title.folder {
        Some(folder) => text_view.then(format!("  {folder}"), palette.content_tertiary),
        None => text_view,
    };
    let header = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .h(HEADER)
        .pl(px(10.) + inset)
        .pr(px(10.))
        .text_role(TextRole::PaneTitle)
        .text_color(text)
        .child(tile_deck(&[tile], px(12.), None, cx))
        .child(div().flex_1().min_w_0().child(text_view));
    let (workspace, session, id) = (workspace.clone(), session.clone(), block.id.clone());
    div()
        .size_full()
        .flex()
        .flex_col()
        .rounded(metrics.pane_radius)
        .overflow_hidden()
        .bg(fill)
        .border_1()
        .border_color(border)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            workspace.update(cx, |workspace, cx| {
                workspace.take_focus(window, cx);
                let core = workspace.core().clone();
                core.update(cx, |core, cx| {
                    core.act(cx, |rex| rex.focus_block(&session, &id))
                });
            });
        })
        .child(header)
        .child(content(block))
}

/// Part 3b draws the terminal of the block here.
fn content(_: &Block) -> impl IntoElement + use<> {
    div().flex_1().min_h_0()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_client::{Rect, Split, SplitId};

    fn block(name: &str) -> Node {
        Node {
            rect: Rect::FULL,
            content: Content::Block(BlockId::new(name)),
        }
    }

    fn split(direction: Direction, ratio: f64, before: Node, after: Node) -> Node {
        let id = SplitId::new("split");
        let split = Split {
            id,
            direction,
            ratio,
            before,
            after,
        };
        Node {
            rect: Rect::FULL,
            content: Content::Split(split.into()),
        }
    }

    #[test]
    fn splits_share_the_area_around_the_gap() {
        let right = split(Direction::Vertical, 0.25, block("b"), block("c"));
        let layout = split(Direction::Horizontal, 0.5, block("a"), right);
        let area = Bounds::new(point(px(0.), px(0.)), size(px(208.), px(108.)));
        let found = places(&layout, area, px(8.));
        let at = |x, y, w, h| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        let expected = [
            ("a", at(0., 0., 100., 108.)),
            ("b", at(108., 0., 100., 25.)),
            ("c", at(108., 33., 100., 75.)),
        ];
        assert_eq!(
            found,
            expected.map(|(name, bounds)| (BlockId::new(name), bounds))
        );
    }
}
