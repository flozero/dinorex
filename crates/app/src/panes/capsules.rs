//! The minimized floating windows: a row of capsules in a corner of the panes. A click brings one
//! back, a drag takes them all to another corner.

use super::hold::Hold;
use super::layers::nearest_corner;
use super::surface::{Row, SurfaceFrame};
use super::{PaneArea, layers::Float};
use crate::reorder;
use crate::tab_parts::badge_color;
use crate::workspace::Named;
use dinorex_ui::{Settings, TextRole, Typography, fading_text, tile_deck, update_settings};
use gpui::{
    AnyElement, Bounds, Context, MouseButton, MouseDownEvent, Pixels, Point, SharedString, div,
    prelude::*, px,
};
use rex_client::LayerId;
use std::time::{Duration, Instant};

const TILE: Pixels = px(14.);
/// A flick sends the capsules where they would be after this time.
const FLICK: Duration = Duration::from_millis(180);
/// The speed of a flick is the one of its last moments.
const LAST_MOMENTS: Duration = Duration::from_millis(80);

pub struct CapsuleDrag {
    layer: LayerId,
    /// The place of its capsule at the press.
    from: Bounds<Pixels>,
    pressed_at: Point<Pixels>,
    /// `None` until it moves: it can still be a click.
    moved: Option<Point<Pixels>>,
    path: Vec<(Instant, Point<Pixels>)>,
}

impl CapsuleDrag {
    pub fn move_to(&mut self, at: Point<Pixels>) {
        let moved = at - self.pressed_at;
        if self.moved.is_none() && !reorder::is_drag(moved) {
            return;
        }
        self.moved = Some(moved);
        self.path.push((Instant::now(), moved));
    }

    /// The way it still wants to go when it is released.
    fn flick(&self) -> Point<Pixels> {
        let now = Instant::now();
        let is_recent = |(at, _): &&(Instant, Point<Pixels>)| now - *at < LAST_MOMENTS;
        let first = self.path.iter().find(is_recent);
        let (Some((start, from)), Some((end, to))) = (first, self.path.last()) else {
            return Point::default();
        };
        let time = (*end - *start).as_secs_f32();
        match time > 0. {
            true => (*to - *from) * (FLICK.as_secs_f32() / time),
            false => Point::default(),
        }
    }
}

impl PaneArea {
    pub(super) fn capsule_row(&self, cx: &gpui::App) -> Row {
        let carried = match &self.hold {
            Some(Hold::Capsules(drag)) => drag.moved.unwrap_or_default(),
            _ => Point::default(),
        };
        Row {
            corner: Settings::get(cx).minimized_corner,
            carried,
        }
    }

    pub(super) fn drop_capsules(&mut self, drag: CapsuleDrag, cx: &mut Context<Self>) {
        let Some(moved) = drag.moved else {
            self.workspace.update(cx, |workspace, cx| {
                workspace.restore_layer(&drag.layer, cx);
            });
            return;
        };
        let at = drag.from.center() + moved + drag.flick();
        let corner = nearest_corner(at, self.room.area);
        update_settings(cx, |settings| settings.minimized_corner = corner);
    }

    /// The icon and the title of a layer that is a capsule, or becomes one.
    pub(super) fn capsule(
        &self,
        frame: &SurfaceFrame,
        float: &Float,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let workspace = self.workspace.read(cx);
        let session = workspace.session(cx)?;
        let core = workspace.core().read(cx);
        let blocks = float.layout.blocks();
        let first = session.block(blocks.first()?)?;
        let tiles = blocks.iter().filter_map(|block| session.block(block));
        let tiles: Vec<_> = tiles.map(|block| core.block_tile(block)).collect();
        let badges = blocks.iter().filter_map(|block| core.badge(block));
        let badge = badges.max().map(|badge| badge_color(badge, cx));
        let title = fading_text(core.block_title(first).plain());
        let content = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .size_full()
            .px(px(10.))
            .text_role(TextRole::Row)
            .opacity(frame.surface.capsule)
            .child(tile_deck(&tiles, TILE, badge, cx))
            .child(div().flex_1().min_w_0().child(title));
        if !float.is_minimized || frame.is_leaving {
            return Some(content.into_any_element());
        }

        let named = Named::Pane(session.id.clone(), first.id.clone());
        let (layer, from) = (float.id.clone(), frame.surface.bounds);
        let press = cx.listener(move |this, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            this.workspace
                .update(cx, |workspace, cx| workspace.close_card_now(cx));
            this.hold = Some(Hold::Capsules(CapsuleDrag {
                layer: layer.clone(),
                from,
                pressed_at: event.position,
                moved: None,
                path: Vec::new(),
            }));
            cx.notify();
        });
        let menu = cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            this.workspace.update(cx, |workspace, cx| {
                workspace.open_menu(named.clone(), event.position, window, cx)
            });
        });
        let is_hovered = self.hovered_capsule.as_ref() == Some(&float.id);
        let card = is_hovered.then(|| workspace.openers.card.mark());
        let hover = cx.listener({
            let (layer, about) = (
                float.id.clone(),
                Named::Pane(session.id.clone(), first.id.clone()),
            );
            move |this, hovered: &bool, _, cx| {
                this.hovered_capsule = hovered.then(|| layer.clone());
                this.workspace.update(cx, |workspace, cx| match hovered {
                    true => workspace.hover_about(about.clone(), cx),
                    false => workspace.leave_card(cx),
                });
                cx.notify();
            }
        });
        let id = SharedString::from(format!("capsule {}", float.id));
        let capsule = content
            .id(id)
            .relative()
            .children(card)
            .on_hover(hover)
            .on_mouse_down(MouseButton::Left, press)
            .on_mouse_down(MouseButton::Right, menu);
        Some(capsule.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::super::places::tests::at;
    use super::*;
    use gpui::point;

    fn pressed() -> CapsuleDrag {
        CapsuleDrag {
            layer: LayerId::new("l"),
            from: at(0., 0., 176., 30.),
            pressed_at: point(px(10.), px(10.)),
            moved: None,
            path: Vec::new(),
        }
    }

    #[test]
    fn a_small_move_is_still_a_click() {
        let mut drag = pressed();
        drag.move_to(point(px(11.), px(11.)));
        assert_eq!(drag.moved, None);
        drag.move_to(point(px(60.), px(10.)));
        assert_eq!(drag.moved, Some(point(px(50.), px(0.))));
    }

    #[test]
    fn a_flick_goes_further_the_same_way() {
        let mut drag = pressed();
        let now = Instant::now();
        let before = now - Duration::from_millis(20);
        drag.path = vec![
            (before, point(px(0.), px(0.))),
            (now, point(px(-40.), px(20.))),
        ];
        let flick = drag.flick();
        assert!(flick.x < px(-300.) && flick.y > px(150.));
        drag.path.truncate(1);
        assert_eq!(drag.flick(), Point::default());
    }
}
