//! What the user does to the panes of the tab on screen.

use super::{Named, Workspace};
use crate::panes::{Places, even_ratios, split_around};
use dinorex_ui::{Metrics, Settings};
use gpui::{App, AppContext, ClipboardItem, Context};
use rex_client::{
    Anchor, BlockId, Direction, NewSplit, Rect, SessionId, Side, SplitId, Toward, Window, WindowId,
};
use std::collections::{HashMap, HashSet};

/// How far a key moves a divider, as a share of its split.
const RESIZE_STEP: f32 = 0.05;

/// What autobalance needs to know.
#[derive(Default)]
pub struct Splits {
    /// The panes of each tab of the session on screen, as they were at the last look.
    panes: HashMap<WindowId, HashSet<BlockId>>,
    /// The dividers the user has moved: they stay where they are until Balance Splits.
    kept: HashSet<SplitId>,
}

impl Workspace {
    /// The pane an action is about: the one of the open menu, else the focused one.
    pub fn current_pane(&self, cx: &App) -> Option<(SessionId, BlockId)> {
        if let Some(Named::Pane(session, block)) = &self.target {
            return Some((session.clone(), block.clone()));
        }
        let session = self.session(cx)?;
        let block = session.active()?.focused_block.clone()?;
        Some((session.id.clone(), block))
    }

    /// Runs an action on the current pane, if there is one.
    pub fn with_pane(
        &mut self,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &SessionId, &BlockId, &mut Context<Self>),
    ) {
        if let Some((session, block)) = self.current_pane(cx) {
            run(self, &session, &block, cx);
        }
    }

    /// Opens a shell on that side of a pane, in the same folder.
    pub fn split(
        &mut self,
        session: &SessionId,
        block: &BlockId,
        toward: Toward,
        cx: &mut Context<Self>,
    ) {
        let (direction, side) = side(toward);
        self.core.update(cx, |core, cx| {
            let split = NewSplit {
                anchor: Anchor::Block(block.clone()),
                direction,
                side,
                ratio: 0.5,
                block: core.shell_beside(Some(block)),
                focus: true,
            };
            core.act(cx, |rex| rex.split(session, &split))
        });
    }

    /// Splits a pane along its longer side.
    pub fn split_best_fit(&mut self, session: &SessionId, block: &BlockId, cx: &mut Context<Self>) {
        let found = self.find(session, cx);
        let rect = found.as_ref().and_then(|session| {
            let layout = session.window_of(block)?.tiled()?.layout.as_ref()?;
            layout.rect_of(block)
        });
        let area = self.pane_area;
        let shape = (area.width.into(), area.height.into());
        self.split(
            session,
            block,
            best_side(rect.unwrap_or(Rect::FULL), shape),
            cx,
        );
    }

    /// Gives the focus to a pane of the tab on screen.
    pub fn focus_pane(&mut self, block: &BlockId, cx: &mut Context<Self>) {
        let Some(session) = self.session(cx) else {
            return;
        };
        let focused = session.active().and_then(|tab| tab.focused_block.as_ref());
        if focused != Some(block) {
            self.core.update(cx, |core, cx| {
                core.act(cx, |rex| rex.focus_block(&session.id, block))
            });
        }
    }

    pub fn focus_toward(&mut self, toward: Toward, cx: &mut Context<Self>) {
        if let Some(session) = self.session.clone() {
            self.core.update(cx, |core, cx| {
                core.act(cx, |rex| rex.focus_toward(&session, toward, true))
            });
        }
    }

    pub fn step_pane(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(session) = self.session.clone() {
            self.core.update(cx, |core, cx| {
                core.act(cx, |rex| rex.focus_step(&session, forward, true))
            });
        }
    }

    /// Moves a pane past its neighbour on that side. Without one, the pane goes to that side of
    /// the panes it shares its split with.
    pub fn move_pane(
        &mut self,
        session: &SessionId,
        block: &BlockId,
        toward: Toward,
        cx: &mut Context<Self>,
    ) {
        let Some(found) = self.find(session, cx) else {
            return;
        };
        let Some(tab) = found.window_of(block) else {
            return;
        };
        let (direction, side) = side(toward);
        let beside = tab.neighbour(block, toward).or_else(|| {
            let layout = tab.tiled()?.layout.as_ref()?;
            // In a row, a pane at the end is already on that side.
            let across = match direction {
                Direction::Horizontal => Direction::Vertical,
                Direction::Vertical => Direction::Horizontal,
            };
            let split = split_around(layout, block, across)?;
            let is_in = split.before.blocks().contains(&block);
            let others = if is_in { &split.after } else { &split.before };
            let others = others.blocks();
            let nearest = match side {
                Side::Before => others.first(),
                Side::After => others.last(),
            };
            nearest.map(|other| (*other).clone())
        });
        if let Some(beside) = beside {
            self.core.update(cx, |core, cx| {
                core.act(cx, |rex| {
                    rex.move_block(session, block, &beside, direction, side)
                })
            });
        }
    }

    /// Exchanges a pane with its neighbour on that side.
    pub fn swap_pane(
        &mut self,
        session: &SessionId,
        block: &BlockId,
        toward: Toward,
        cx: &mut Context<Self>,
    ) {
        let found = self.find(session, cx);
        let tab = found.as_ref().and_then(|session| session.window_of(block));
        if let Some(other) = tab.and_then(|tab| tab.neighbour(block, toward)) {
            self.core.update(cx, |core, cx| {
                core.act(cx, |rex| rex.swap_blocks(session, block, &other))
            });
        }
    }

    pub fn toggle_zoom(&mut self, session: &SessionId, block: &BlockId, cx: &mut Context<Self>) {
        let found = self.find(session, cx);
        let tab = found.as_ref().and_then(|session| session.window_of(block));
        let Some(tab) = tab else { return };
        let on = tab.tiled_zoomed_block.as_ref() != Some(block);
        // Alone, a pane already fills its tab.
        if on && tab.blocks().count() < 2 {
            return;
        }
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| rex.zoom(session, block, on))
        });
    }

    /// Closes a pane, and the tab with its last pane.
    pub fn close_pane(&mut self, session: &SessionId, block: &BlockId, cx: &mut Context<Self>) {
        let found = self.find(session, cx);
        let tab = found.as_ref().and_then(|session| session.window_of(block));
        let Some(tab) = tab else { return };
        if tab.blocks().count() < 2 {
            return self.close_tabs(session, std::slice::from_ref(&tab.id), cx);
        }
        let undo = Settings::get(cx).undo_close_limit;
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| rex.close_block(session, block, undo))
        });
    }

    pub fn close_other_panes(
        &mut self,
        session: &SessionId,
        block: &BlockId,
        cx: &mut Context<Self>,
    ) {
        let found = self.find(session, cx);
        let tab = found.as_ref().and_then(|session| session.window_of(block));
        let undo = Settings::get(cx).undo_close_limit;
        let others = tab.into_iter().flat_map(Window::blocks);
        self.core.update(cx, |core, cx| {
            for other in others.filter(|other| other.id != *block) {
                core.act(cx, |rex| rex.close_block(session, &other.id, undo));
            }
        });
    }

    /// Clears the terminal and its modes, when a program has left it in a bad state.
    pub fn reset_pane(&mut self, session: &SessionId, block: &BlockId, cx: &mut Context<Self>) {
        let rex = self.core.read(cx).rex();
        let reset = rex.call_block(session, block, "reset", serde_json::json!({}));
        cx.background_spawn(async move {
            if let Err(error) = reset.await {
                eprintln!("dinorex: the terminal is not reset: {error}");
            }
        })
        .detach();
    }

    pub fn copy_pane_id(&self, block: &BlockId, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(block.to_string()));
    }

    /// Moves the nearest divider around the focused pane that way.
    pub fn resize_pane(&mut self, toward: Toward, cx: &mut Context<Self>) {
        let Some(session) = self.session(cx) else {
            return;
        };
        let Some(tab) = session.active() else { return };
        let layout = tab.tiled().and_then(|layer| layer.layout.as_ref());
        let (Some(layout), Some(block), None) = (layout, &tab.focused_block, &tab.zoomed_block)
        else {
            return;
        };
        let (direction, side) = side(toward);
        let Some(split) = split_around(layout, block, direction) else {
            return;
        };
        let step = match side {
            Side::Before => -RESIZE_STEP,
            Side::After => RESIZE_STEP,
        };
        let places = Places::new(layout, self.pane_area, Metrics::get(cx).into());
        let mut dividers = places.dividers.iter();
        if let Some(divider) = dividers.find(|divider| divider.split == split.id) {
            self.set_ratio(&split.id, divider.moved_by(step), cx);
        }
    }

    /// Puts a divider where the user wants it. Autobalance leaves it there.
    pub fn set_ratio(&mut self, split: &SplitId, ratio: f64, cx: &mut Context<Self>) {
        self.splits.kept.insert(split.clone());
        if let Some(session) = self.session.clone() {
            self.core.update(cx, |core, cx| {
                core.act(cx, |rex| rex.resize_split(&session, split, ratio))
            });
        }
    }

    /// Gives every pane of the tab its even share, the moved dividers included.
    pub fn balance(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session(cx) else {
            return;
        };
        let Some(tab) = session.active() else { return };
        let layout = tab.tiled().and_then(|layer| layer.layout.as_ref());
        for (split, _) in layout.map(even_ratios).unwrap_or_default() {
            self.splits.kept.remove(&split);
        }
        self.even(&session.id, tab, cx);
    }

    /// Evens one split, and leaves its divider to autobalance again.
    pub fn even_split(&mut self, split: &SplitId, cx: &mut Context<Self>) {
        self.splits.kept.remove(split);
        let Some(session) = self.session(cx) else {
            return;
        };
        let Some(tab) = session.active() else { return };
        let changes = ratios_to_change(tab, &HashSet::new());
        if let Some((_, ratio)) = changes.iter().find(|(id, _)| id == split) {
            self.core.update(cx, |core, cx| {
                core.act(cx, |rex| rex.resize_split(&session.id, split, *ratio))
            });
        }
    }

    /// Autobalance: evens a tab of the session on screen when a pane has opened or closed in it.
    pub(super) fn balance_new_panes(&mut self, cx: &mut Context<Self>) {
        let state = self.core.read(cx).state().clone();
        let session = self.session.as_ref().and_then(|id| state.session(id));
        let Some(session) = session.filter(|_| state.is_connected()) else {
            return;
        };
        let mut seen = HashMap::new();
        let mut changed = Vec::new();
        for tab in &session.windows {
            let panes: HashSet<_> = tab.blocks().map(|block| block.id.clone()).collect();
            let before = self.splits.panes.get(&tab.id);
            if before.is_some_and(|before| *before != panes) {
                changed.push(tab);
            }
            seen.insert(tab.id.clone(), panes);
        }
        // Set before the changes below, which come back here.
        self.splits.panes = seen;
        if Settings::get(cx).autobalance_splits {
            for tab in changed {
                self.even(&session.id, tab, cx);
            }
        }
    }

    fn even(&mut self, session: &SessionId, tab: &Window, cx: &mut Context<Self>) {
        let changes = ratios_to_change(tab, &self.splits.kept);
        if changes.is_empty() {
            return;
        }
        self.core.update(cx, |core, cx| {
            for (split, ratio) in &changes {
                core.act(cx, |rex| rex.resize_split(session, split, *ratio));
            }
        });
    }
}

/// The dividers that are not at their even place, without the ones to keep.
fn ratios_to_change(tab: &Window, kept: &HashSet<SplitId>) -> Vec<(SplitId, f64)> {
    const CLOSE: f64 = 0.001;
    let Some(layout) = tab.tiled().and_then(|layer| layer.layout.as_ref()) else {
        return Vec::new();
    };
    let mut ratios = even_ratios(layout);
    ratios.retain(|(id, ratio)| {
        let now = layout.split(id).map(|split| split.ratio);
        !kept.contains(id) && now.is_some_and(|now| (now - ratio).abs() > CLOSE)
    });
    ratios
}

/// The split that puts something on that side.
fn side(toward: Toward) -> (Direction, Side) {
    match toward {
        Toward::Left => (Direction::Horizontal, Side::Before),
        Toward::Right => (Direction::Horizontal, Side::After),
        Toward::Up => (Direction::Vertical, Side::Before),
        Toward::Down => (Direction::Vertical, Side::After),
    }
}

/// Right for a wide pane, down for a tall one.
fn best_side(pane: Rect, (width, height): (f64, f64)) -> Toward {
    match pane.w * width >= pane.h * height {
        true => Toward::Right,
        false => Toward::Down,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_fit_cuts_the_longer_side() {
        let half = Rect {
            w: 0.5,
            ..Rect::FULL
        };
        assert_eq!(best_side(Rect::FULL, (1000., 600.)), Toward::Right);
        assert_eq!(best_side(half, (1000., 600.)), Toward::Down);
        assert_eq!(best_side(half, (1000., 400.)), Toward::Right);
    }
}
