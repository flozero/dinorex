//! What the user does to the panes of the tab on screen.

use super::floating::layout_of;
use super::{Named, Workspace};
use crate::panes::{Places, split_around};
use dinorex_ui::Metrics;
use gpui::{App, ClipboardItem, Context};
use rex_client::{
    Anchor, Block, BlockId, BlockSpec, Direction, NewSplit, Rect, SessionId, Side, SplitId, Toward,
};

impl Workspace {
    /// The pane an action is about: the target, else the one that has the focus in the current tab.
    pub fn current_pane(&self, cx: &App) -> Option<(SessionId, BlockId)> {
        if let Some(Named::Pane(session, block)) = &self.target {
            return Some((session.clone(), block.clone()));
        }
        let (session, tab) = self.current_tab(cx)?;
        if self.target.is_none() && self.is_elsewhere(&tab, cx) {
            return None;
        }
        let found = self.find(&session, cx)?;
        let block = found.window(&tab)?.focused_block.clone()?;
        Some((session, block))
    }

    pub fn current_block(&self, cx: &App) -> Option<Block> {
        let (session, block) = self.current_pane(cx)?;
        self.find(&session, cx)?.block(&block).cloned()
    }

    /// Whether the target of an action is a pane that this window does not show now.
    pub fn target_is_hidden(&self, cx: &App) -> bool {
        let Some((session, block)) = self.current_pane(cx).filter(|_| self.target.is_some()) else {
            return false;
        };
        !self.is_on_screen(&session, &block, cx)
    }

    /// Whether this window shows this pane now.
    pub fn is_on_screen(&self, session: &SessionId, block: &BlockId, cx: &App) -> bool {
        let session = self.session(cx).filter(|shown| shown.id == *session);
        let tab = session.as_ref().and_then(|session| self.tab(session));
        tab.is_some_and(|tab| {
            tab.block(block).is_some() && tab.is_visible(block) && !self.is_elsewhere(&tab.id, cx)
        })
    }

    /// Whether the user sees this pane while this window is in front.
    pub fn is_watched(&self, session: &SessionId, block: &BlockId, cx: &App) -> bool {
        self.settings().is_none() && self.is_on_screen(session, block, cx)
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
        let shell = self.core.read(cx).shell_beside(Some(block), cx);
        self.split_with(session, block, toward, shell, cx);
    }

    /// Opens a block of any type on that side of a pane.
    pub fn split_with(
        &mut self,
        session: &SessionId,
        beside: &BlockId,
        toward: Toward,
        block: BlockSpec,
        cx: &mut Context<Self>,
    ) {
        let (direction, side) = side(toward);
        let split = NewSplit {
            anchor: Anchor::Block(beside.clone()),
            direction,
            side,
            ratio: 0.5,
            block,
            focus: true,
        };
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| rex.split(session, &split))
        });
    }

    /// Splits a pane along its longer side.
    pub fn split_best_fit(&mut self, session: &SessionId, block: &BlockId, cx: &mut Context<Self>) {
        let toward = self.best_side_of(session, block, cx);
        self.split(session, block, toward, cx);
    }

    /// Where a pane has the most room to give.
    pub fn best_side_of(&self, session: &SessionId, block: &BlockId, cx: &App) -> Toward {
        let found = self.find(session, cx);
        let rect = found.as_ref().and_then(|session| {
            let tab = session.window_of(block)?;
            let around = tab.layer_of(block)?.bounds;
            let rect = layout_of(tab, block)?.rect_of(block)?;
            Some(Rect {
                w: rect.w * around.w,
                h: rect.h * around.h,
                ..rect
            })
        });
        let area = self.pane_area;
        let shape = (area.width.into(), area.height.into());
        best_side(rect.unwrap_or(Rect::FULL), shape)
    }

    /// Gives the focus to a pane of the tab on screen.
    pub fn focus_pane(&mut self, block: &BlockId, cx: &mut Context<Self>) {
        let Some(session) = self.session(cx) else {
            return;
        };
        let focused = self
            .tab(&session)
            .and_then(|tab| tab.focused_block.as_ref());
        if focused != Some(block) {
            self.core.update(cx, |core, cx| {
                let _ = core.try_act(cx, |rex| rex.focus_block(&session.id, block));
            });
        }
    }

    /// `wrap`: past the edge comes the pane at the other end.
    pub fn focus_toward(&mut self, toward: Toward, wrap: bool, cx: &mut Context<Self>) {
        self.with_pane(cx, |this, session, block, cx| {
            this.core.update(cx, |core, cx| {
                let _ = core.try_act(cx, |rex| rex.focus_toward(session, block, toward, wrap));
            });
            this.raise_focused(cx);
        });
    }

    pub fn step_pane(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.with_pane(cx, |this, session, block, cx| {
            this.core.update(cx, |core, cx| {
                let _ = core.try_act(cx, |rex| rex.focus_step(session, block, forward, true));
            });
            this.raise_focused(cx);
        });
    }

    /// Moves a pane past its neighbour on that side. Without one, the pane goes to that side of
    /// the panes it shares its split with. A floating one goes that way with its window.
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
        let layer = tab.layer_of(block);
        if let Some(layer) = layer.filter(|layer| !layer.is_tiled()) {
            return self.step_layer(session, layer, toward, cx);
        }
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
        let is_zoomed = tab.is_some_and(|tab| tab.is_zoomed(block));
        self.set_zoomed(session, block, !is_zoomed, cx);
    }

    pub fn set_zoomed(
        &mut self,
        session: &SessionId,
        block: &BlockId,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let found = self.find(session, cx);
        let tab = found.as_ref().and_then(|session| session.window_of(block));
        let Some(tab) = tab else { return };
        // Alone, a pane already fills its tab.
        if on == tab.is_zoomed(block) || on && tab.blocks().count() < 2 {
            return;
        }
        self.core.update(cx, |core, cx| {
            core.act(cx, |rex| rex.zoom(session, block, on))
        });
    }

    pub fn copy_pane_id(&self, block: &BlockId, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(block.to_string()));
    }

    /// Moves the nearest divider around the current pane that way, by this share of its split. A
    /// floating window without one changes size.
    pub fn resize_pane(&mut self, toward: Toward, share: f32, cx: &mut Context<Self>) {
        let Some((session, block)) = self.current_pane(cx) else {
            return;
        };
        let found = self.find(&session, cx);
        let tab = found.as_ref().and_then(|session| session.window_of(&block));
        let layer = tab.and_then(|tab| tab.layer_of(&block));
        let Some((layer, layout)) = layer.and_then(|layer| Some((layer, layer.layout.as_ref()?)))
        else {
            return;
        };
        let (direction, side) = side(toward);
        let Some(split) = split_around(layout, &block, direction) else {
            if !layer.is_tiled() {
                self.stretch_layer(&session, layer, toward, share.into(), cx);
            }
            return;
        };
        let share = match side {
            Side::Before => -share,
            Side::After => share,
        };
        let mut area = self.pane_area;
        area.width *= layer.bounds.w as f32;
        area.height *= layer.bounds.h as f32;
        let places = Places::new(layout, area, Metrics::get(cx).into());
        let mut dividers = places.dividers.iter();
        if let Some(divider) = dividers.find(|divider| divider.split == split.id) {
            let ratio = divider.moved_by(share);
            self.core.update(cx, |core, cx| {
                core.set_ratio(&session, &split.id, ratio, cx)
            });
        }
    }

    /// Puts a divider where the user wants it. Autobalance leaves it there.
    pub fn set_ratio(&mut self, split: &SplitId, ratio: f64, cx: &mut Context<Self>) {
        if let Some(session) = self.session.clone() {
            self.core
                .update(cx, |core, cx| core.set_ratio(&session, split, ratio, cx));
        }
    }

    /// Gives every pane of the tab its even share, the moved dividers included.
    pub fn balance(&mut self, cx: &mut Context<Self>) {
        let pane = self.current_pane(cx);
        let Some((session, block)) =
            pane.and_then(|(session, block)| Some((self.find(&session, cx)?, block)))
        else {
            return;
        };
        if let Some(tab) = session.window_of(&block) {
            self.core
                .update(cx, |core, cx| core.balance(&session.id, tab, cx));
        }
    }

    /// Evens one split, and leaves its divider to autobalance again.
    pub fn even_split(&mut self, split: &SplitId, cx: &mut Context<Self>) {
        let Some(session) = self.session(cx) else {
            return;
        };
        if let Some(tab) = self.tab(&session) {
            self.core
                .update(cx, |core, cx| core.even_split(&session.id, tab, split, cx));
        }
    }
}

/// The split that puts something on that side.
pub fn side(toward: Toward) -> (Direction, Side) {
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
