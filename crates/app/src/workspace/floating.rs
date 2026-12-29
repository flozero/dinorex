//! What the user does to the floating windows of a tab.

use super::Workspace;
use super::panes::side;
use crate::panes::{floated_place, new_place, split_around};
use gpui::{App, Context};
use rex_client::{
    BlockId, Direction, Layer, LayerId, Node, Rect, SessionId, Side, Toward, Window as Tab,
};
use std::collections::HashMap;

/// How far Move Pane and Resize Pane go, in shares of the tab.
const STEP: f64 = 0.05;

/// Where a pane of the layout was before it floated: on that side of this other pane.
#[derive(Clone, Debug, PartialEq)]
struct Dock {
    beside: BlockId,
    direction: Direction,
    side: Side,
}

#[derive(Default)]
pub(super) struct Floating {
    docks: HashMap<BlockId, Dock>,
    /// The last window that Minimize Floating Window has hidden, and the pane that had the focus
    /// then: until the user goes elsewhere, the same key brings it back.
    minimized: Option<(LayerId, Option<BlockId>)>,
}

impl Workspace {
    pub fn toggle_float(&mut self, session: &SessionId, block: &BlockId, cx: &mut Context<Self>) {
        let found = self.find(session, cx);
        let Some(tab) = found.as_ref().and_then(|found| found.window_of(block)) else {
            return;
        };
        if tab.floats(block) {
            return self.dock(session, tab, block, cx);
        }
        let Some(layout) = tiles(tab).filter(|layout| layout.blocks().len() > 1) else {
            return;
        };
        let place = floated_place(layout.rect_of(block).unwrap_or(Rect::FULL));
        self.float(session, tab, block, place, cx);
    }

    /// Takes a pane out of the layout, to this place.
    pub fn float(
        &mut self,
        session: &SessionId,
        tab: &Tab,
        block: &BlockId,
        place: Rect,
        cx: &mut Context<Self>,
    ) {
        if let Some(dock) = tiles(tab).and_then(|layout| dock_of(layout, block)) {
            self.floating.docks.insert(block.clone(), dock);
        }
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| rex.float_block(session, block, place))?;
            core.act(cx, |rex| rex.focus_block(session, block))
        });
    }

    /// Puts a floating pane back in the layout: where it was, else beside the largest pane.
    fn dock(&mut self, session: &SessionId, tab: &Tab, block: &BlockId, cx: &mut Context<Self>) {
        let Some(layout) = tiles(tab) else {
            // Nothing is left to put it beside: a tab of its own is the same.
            let after = self.find(session, cx).and_then(|session| {
                let mut tabs = session
                    .windows
                    .iter()
                    .skip_while(|other| other.id != tab.id);
                tabs.nth(1).map(|tab| tab.id.clone())
            });
            let made = self.core.update(cx, |core, cx| {
                core.pane_to_tab(session, block, session, after.as_ref(), cx)
            });
            if let Some(made) = made {
                self.go_to(session, &made, cx);
            }
            return;
        };
        let was = self.floating.docks.remove(block);
        let was = was.filter(|dock| layout.blocks().contains(&&dock.beside));
        let Some(dock) = was.or_else(|| self.largest(session, layout, cx)) else {
            return;
        };
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| {
                rex.move_block(session, block, &dock.beside, dock.direction, dock.side)
            })?;
            core.act(cx, |rex| rex.focus_block(session, block))
        });
    }

    fn largest(&self, session: &SessionId, layout: &Node, cx: &App) -> Option<Dock> {
        let room = |block: &BlockId| layout.rect_of(block).map_or(0., |rect| rect.w * rect.h);
        let blocks = layout.blocks().into_iter();
        let beside = blocks.max_by(|one, two| room(one).total_cmp(&room(two)))?;
        let (direction, side) = side(self.best_side_of(session, beside, cx));
        Some(Dock {
            beside: beside.clone(),
            direction,
            side,
        })
    }

    /// Before the last panes of the layout close, a floating one takes their place: a tab does
    /// not go away with panes in it.
    pub(super) fn keep_layout(
        &mut self,
        session: &SessionId,
        closing: &[BlockId],
        cx: &mut Context<Self>,
    ) {
        let found = self.find(session, cx);
        let first = closing.first();
        let tab = first.and_then(|block| found.as_ref()?.window_of(block));
        let Some((tab, layout)) = tab.and_then(|tab| Some((tab, tiles(tab)?))) else {
            return;
        };
        if let Some((next, beside)) = next_in_layout(tab, layout, closing) {
            self.core.update(cx, |core, cx| {
                core.act(cx, |rex| {
                    rex.move_block(session, &next, &beside, Direction::Horizontal, Side::After)
                })
            });
        }
    }

    /// Opens a shell in a new window over the tab on screen.
    pub fn new_floating(&mut self, cx: &mut Context<Self>) {
        let Some((session, tab)) = self.current_tab(cx) else {
            return;
        };
        let found = self.find(&session, cx);
        let Some(tab) = found.as_ref().and_then(|session| session.window(&tab)) else {
            return;
        };
        let shell = self
            .core
            .read(cx)
            .shell_beside(tab.focused_block.as_ref(), cx);
        let floats: Vec<_> = shown(tab).map(|layer| layer.bounds).collect();
        let place = new_place(&floats);
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| {
                rex.new_floating(&session, &tab.id, &shell, place, true)
            })
        });
    }

    /// A drag has put the window there.
    pub fn place_layer(&mut self, layer: &LayerId, place: Rect, cx: &mut Context<Self>) {
        if let Some(session) = self.session.clone() {
            // The screen already shows a refusal.
            self.core.update(cx, |core, cx| {
                let _ = core.try_act(cx, |rex| rex.resize_layer(&session, layer, place));
            });
        }
    }

    /// Puts the window of a pane in front of the others, if it floats.
    pub fn raise_pane(&mut self, block: &BlockId, cx: &mut Context<Self>) {
        let Some(session) = self.session(cx) else {
            return;
        };
        let tab = session.window_of(block);
        let front = tab.and_then(|tab| shown(tab).last());
        let layer = tab.and_then(|tab| tab.layer_of(block));
        let Some(layer) = layer.filter(|layer| !layer.is_tiled()) else {
            return;
        };
        if front.is_some_and(|front| front.id != layer.id) {
            self.core.update(cx, |core, cx| {
                let _ = core.try_act(cx, |rex| rex.raise_layer(&session.id, &layer.id));
            });
        }
    }

    /// The same for the pane that has just got the focus.
    pub(super) fn raise_focused(&mut self, cx: &mut Context<Self>) {
        let session = self.session(cx);
        let tab = session.as_ref().and_then(|session| self.tab(session));
        if let Some(block) = tab.and_then(|tab| tab.focused_block.clone()) {
            self.raise_pane(&block, cx);
        }
    }

    pub fn minimize_pane(&mut self, session: &SessionId, block: &BlockId, cx: &mut Context<Self>) {
        let found = self.find(session, cx);
        let tab = found.as_ref().and_then(|session| session.window_of(block));
        let layer = tab.and_then(|tab| tab.layer_of(block));
        if let Some(layer) = layer.filter(|layer| !layer.is_tiled()) {
            self.minimize_layer(session, &layer.id, cx);
        }
    }

    fn minimize_layer(&mut self, session: &SessionId, layer: &LayerId, cx: &mut Context<Self>) {
        let done = self.core.update(cx, |core, cx| {
            core.act(cx, |rex| rex.minimize_layer(session, layer))
        });
        if done.is_some() {
            let found = self.find(session, cx);
            let tab = found
                .as_ref()
                .and_then(|found| found.window_of_layer(layer));
            let focused = tab.and_then(|tab| tab.focused_block.clone());
            self.floating.minimized = Some((layer.clone(), focused));
        }
    }

    pub fn restore_layer(&mut self, layer: &LayerId, cx: &mut Context<Self>) {
        self.floating.minimized = None;
        if let Some(session) = self.session.clone() {
            self.core.update(cx, |core, cx| {
                core.act(cx, |rex| rex.restore_layer(&session, layer))
            });
        }
    }

    /// Minimizes the floating window that has the focus. Pressed again, it brings it back.
    pub fn toggle_minimized(&mut self, cx: &mut Context<Self>) {
        let Some((session, block)) = self.current_pane(cx) else {
            return;
        };
        let found = self.find(&session, cx);
        let Some(tab) = found.as_ref().and_then(|found| found.window_of(&block)) else {
            return;
        };
        let last = self.floating.minimized.as_ref();
        let last = last.filter(|(_, focused)| focused.as_ref() == Some(&block));
        let last = last.and_then(|(layer, _)| tab.layer(layer));
        if let Some(last) = last.filter(|layer| layer.is_minimized()) {
            return self.restore_layer(&last.id, cx);
        }
        if tab.floats(&block) {
            return self.minimize_pane(&session, &block, cx);
        }
        let mut minimized = tab.floating().filter(|layer| layer.is_minimized());
        if let Some(layer) = minimized.next_back() {
            self.restore_layer(&layer.id, cx);
        }
    }

    /// Minimizes every floating window of the tab, or shows them all again.
    pub fn toggle_all_minimized(&mut self, cx: &mut Context<Self>) {
        let Some((session, tab)) = self.current_tab(cx) else {
            return;
        };
        let found = self.find(&session, cx);
        let Some(tab) = found.as_ref().and_then(|session| session.window(&tab)) else {
            return;
        };
        let mut to_hide: Vec<_> = shown(tab).map(|layer| layer.id.clone()).collect();
        if to_hide.is_empty() {
            let minimized: Vec<_> = tab.floating().map(|layer| layer.id.clone()).collect();
            for layer in minimized {
                self.restore_layer(&layer, cx);
            }
            return;
        }
        if tiles(tab).is_none() {
            // Something stays on screen.
            to_hide.pop();
        }
        for layer in to_hide {
            self.minimize_layer(&session, &layer, cx);
        }
        self.floating.minimized = None;
    }

    /// Moves the window of a floating pane a step that way.
    pub(super) fn step_layer(
        &mut self,
        session: &SessionId,
        layer: &Layer,
        toward: Toward,
        cx: &mut Context<Self>,
    ) {
        let place = stepped(layer.bounds, toward);
        self.core.update(cx, |core, cx| {
            let _ = core.try_act(cx, |rex| rex.resize_layer(session, &layer.id, place));
        });
    }

    /// Moves the right or the bottom edge of the window of a floating pane that way.
    pub(super) fn stretch_layer(
        &mut self,
        session: &SessionId,
        layer: &Layer,
        toward: Toward,
        share: f64,
        cx: &mut Context<Self>,
    ) {
        let place = stretched(layer.bounds, toward, share);
        self.core.update(cx, |core, cx| {
            let _ = core.try_act(cx, |rex| rex.resize_layer(session, &layer.id, place));
        });
    }
}

/// The layout under the floating windows.
pub(super) fn tiles(tab: &Tab) -> Option<&Node> {
    tab.tiled()?.layout.as_ref()
}

/// The layout with this pane, floating or not.
pub(super) fn layout_of<'a>(tab: &'a Tab, block: &BlockId) -> Option<&'a Node> {
    tab.layer_of(block)?.layout.as_ref()
}

/// The floating windows that are not minimized, the front one last.
fn shown(tab: &Tab) -> impl DoubleEndedIterator<Item = &Layer> {
    tab.floating().filter(|layer| !layer.is_minimized())
}

/// The nearest pane that shares its split with this one, and the side of it this one is on.
fn dock_of(layout: &Node, block: &BlockId) -> Option<Dock> {
    let (split, is_before) = [Direction::Horizontal, Direction::Vertical]
        .into_iter()
        .filter_map(|direction| split_around(layout, block, direction))
        .map(|split| (split, split.before.blocks().contains(&block)))
        .min_by_key(|(split, _)| split.before.blocks().len() + split.after.blocks().len())?;
    let (others, side) = match is_before {
        true => (split.after.blocks(), Side::Before),
        false => (split.before.blocks(), Side::After),
    };
    let beside = match is_before {
        true => others.first(),
        false => others.last(),
    };
    Some(Dock {
        beside: (*beside?).clone(),
        direction: split.direction,
        side,
    })
}

/// The floating pane that goes into the layout when all of it closes, and the pane it goes
/// beside. The front window comes first, and minimized ones last.
fn next_in_layout(tab: &Tab, layout: &Node, closing: &[BlockId]) -> Option<(BlockId, BlockId)> {
    let tiled = layout.blocks();
    if !tiled.iter().all(|block| closing.contains(block)) {
        return None;
    }
    let minimized = tab.floating().filter(|layer| layer.is_minimized());
    let layers = shown(tab).rev().chain(minimized.rev());
    let mut blocks = layers.flat_map(|layer| &layer.blocks);
    let next = blocks.find(|block| !closing.contains(&block.id))?;
    Some((next.id.clone(), (*tiled.first()?).clone()))
}

fn stepped(place: Rect, toward: Toward) -> Rect {
    let (x, y) = match toward {
        Toward::Left => (-STEP, 0.),
        Toward::Right => (STEP, 0.),
        Toward::Up => (0., -STEP),
        Toward::Down => (0., STEP),
    };
    Rect {
        x: place.x + x,
        y: place.y + y,
        ..place
    }
    .fitted()
}

fn stretched(place: Rect, toward: Toward, share: f64) -> Rect {
    let (w, h) = match toward {
        Toward::Left => (-share, 0.),
        Toward::Right => (share, 0.),
        Toward::Up => (0., -share),
        Toward::Down => (0., share),
    };
    // Near the edge there can be less room than a step.
    let sized = |size: f64, by: f64, start: f64| (size + by).max(STEP).min(1. - start);
    Rect {
        w: sized(place.w, w, place.x),
        h: sized(place.h, h, place.y),
        ..place
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::places::tests::{block, split};

    fn place() -> Rect {
        Rect {
            x: 0.2,
            y: 0.2,
            w: 0.6,
            h: 0.6,
        }
    }

    #[test]
    fn a_step_stops_at_the_edge() {
        assert!((stepped(place(), Toward::Left).x - 0.15).abs() < 1e-9);
        let mut last = place();
        for _ in 0..20 {
            last = stepped(last, Toward::Down);
        }
        assert!((last.y - 0.4).abs() < 1e-9);
        assert_eq!(last.h, 0.6);
    }

    #[test]
    fn a_window_grows_to_the_right_and_down() {
        assert!((stretched(place(), Toward::Right, 0.1).w - 0.7).abs() < 1e-9);
        assert!((stretched(place(), Toward::Right, 0.9).w - 0.8).abs() < 1e-9);
        assert!((stretched(place(), Toward::Up, 0.9).h - STEP).abs() < 1e-9);
        let corner = Rect {
            x: 0.97,
            y: 0.98,
            w: 0.03,
            h: 0.02,
        };
        assert_eq!(stretched(corner, Toward::Right, 0.1).w, 1. - corner.x);
        assert_eq!(stretched(corner, Toward::Up, 0.1).h, 1. - corner.y);
    }

    #[test]
    fn a_pane_remembers_its_nearest_neighbour() {
        let right = split("right", Direction::Vertical, 0.5, block("b"), block("c"));
        let layout = split("all", Direction::Horizontal, 0.5, block("a"), right);
        let dock = |name: &str| dock_of(&layout, &BlockId::new(name)).unwrap();
        let c = dock("c");
        assert_eq!(
            (c.beside, c.direction, c.side),
            (BlockId::new("b"), Direction::Vertical, Side::After)
        );
        let a = dock("a");
        assert_eq!((a.beside, a.side), (BlockId::new("b"), Side::Before));
        assert!(dock_of(&block("a"), &BlockId::new("a")).is_none());
    }
}
