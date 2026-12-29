//! Carrying panes and windows further than one request of the server can. When it refuses a part,
//! everything goes back where it was: each step says how, with `repair`.

mod home;

use std::time::Duration;

use serde_json::json;

use crate::ids::*;
use crate::layout::{Anchor, Place};
use crate::rex::Rex;
use crate::spec::{BlockSpec, NewSplit};
use crate::view::{Direction, Layer, Node, Rect, Side, Window, default_label};
use crate::{Error, Result};
use home::{Home, Origin, first, next_window, rebuild};

impl Rex {
    /// Moves windows, in this order, just before another one or to the end. `to` can be another
    /// session: see `transfer_window`. With `focus`, the last one becomes active.
    pub fn carry_windows(
        &self,
        from: &SessionId,
        windows: &[WindowId],
        to: &SessionId,
        before: Option<&WindowId>,
        focus: bool,
    ) -> Result<()> {
        let mut windows = windows.to_vec();
        let mut ids: Vec<_> = windows.iter_mut().map(|window| &mut window.0).collect();
        let view = self.session_with(from, &mut ids)?;
        self.chained([from, to], |chain| {
            chain.repair().focus_again([from, to])?;
            for window in &windows {
                let next = next_window(&view, window);
                if from == to {
                    chain.move_window(from, window, before)?;
                    chain.repair().move_window(from, window, next.as_ref())?;
                } else {
                    let moved = view.window(window).ok_or(Error::Unknown("window"))?;
                    chain.move_to_session(from, moved.clone(), to, before, focus)?;
                    chain
                        .repair()
                        .transfer_back(to, window, from, next.as_ref())?;
                }
            }
            match windows.last() {
                Some(last) if focus && from == to => chain.focus_window(to, last),
                _ => Ok(()),
            }
        })
    }

    /// Moves a pane to a window of its own, just before another one or at the end. Returns the
    /// id of that window, which can be pending.
    pub fn carry_block_out(
        &self,
        from: &SessionId,
        block: &BlockId,
        to: &SessionId,
        before: Option<&WindowId>,
        focus: bool,
    ) -> Result<WindowId> {
        let block = &mut block.clone();
        let view = self.session_with(from, &mut [&mut block.0])?;
        let origin = Origin::of(&view, block)?;
        self.chained([from, to], |chain| {
            chain.repair().focus_again([from, to])?;
            let moved = chain.take_out(from, &origin, focus)?;
            let window = moved.id.clone();
            match from == to {
                true if before.is_some() || origin.is_alone() => {
                    chain.move_window(from, &window, before)?;
                }
                true => {}
                false => chain.move_to_session(from, moved, to, before, focus)?,
            }
            Ok(window)
        })
    }

    /// Moves a pane to a place among the panes of a window, which can be in another session.
    pub fn carry_block(
        &self,
        from: &SessionId,
        block: &BlockId,
        to: &SessionId,
        place: &Place,
    ) -> Result<()> {
        let block = &mut block.clone();
        let view = self.session_with(from, &mut [&mut block.0])?;
        let origin = Origin::of(&view, block)?;
        self.chained([from, to], |chain| {
            if from != to {
                chain.repair().focus_again([from, to])?;
                let moved = chain.take_out(from, &origin, false)?;
                let window = moved.id.clone();
                chain.move_to_session(from, moved, to, None, false)?;
                chain
                    .repair()
                    .transfer_back(to, &window, from, origin.next.as_ref())?;
            }
            chain.put(to, block, place)?;
            chain.focus_block(to, block)
        })
    }

    /// Makes the floating layer in front the layout of its window, whose own panes have all closed.
    /// The server cannot put a pane in an empty layout: everything goes to a new window, at the
    /// same place. Returns its id, which can be pending.
    pub fn fill_layout(&self, session: &SessionId, window: &WindowId) -> Result<WindowId> {
        let window = &mut window.clone();
        let view = self.session_with(session, &mut [&mut window.0])?;
        let old = view.window(window).ok_or(Error::Unknown("window"))?;
        let mut shown = old.floating().filter(|layer| !layer.is_minimized());
        let front = shown.next_back().or(old.floating().next_back());
        let front = front.ok_or(Error::Unknown("layer"))?;
        let layout = front.layout.as_ref().ok_or(Error::Unknown("block"))?;
        let main = first(layout);
        let origin = Origin::of(&view, main)?;
        let is_active = view.active_window.as_ref() == Some(window);
        self.chained([session, session], |chain| {
            chain.repair().focus_again([session, session])?;
            let new = chain.take_out(session, &origin, is_active)?.id;
            for (block, place) in rebuild(layout) {
                chain.put(session, &block, &place)?;
            }
            for layer in old.floating().filter(|layer| layer.id != front.id) {
                chain.float_beside(session, layer, main)?;
            }
            if old.label != default_label("Window", old.id.as_str()) {
                chain.label_window(session, &new, &old.label)?;
            }
            chain.move_window(session, &new, origin.next.as_ref())?;
            match &old.focused_block {
                Some(focused) if is_active => chain.focus_block(session, focused)?,
                _ => {}
            }
            Ok(new)
        })
    }

    /// Makes this layer again in the window of `beside`.
    fn float_beside(&self, session: &SessionId, layer: &Layer, beside: &BlockId) -> Result<()> {
        let Some(layout) = &layer.layout else {
            return Ok(());
        };
        self.put_beside(session, first(layout), beside)?;
        let made = self.float_block(session, first(layout), layer.bounds)?;
        for (block, place) in rebuild(layout) {
            self.put(session, &block, &place)?;
        }
        match layer.is_minimized() {
            true => self.minimize_layer(session, &made),
            false => Ok(()),
        }
    }

    /// Moves every pane of these windows to a place among the panes of another window, which can
    /// be in another session. Each window keeps its layout, and they come in this order.
    pub fn carry_windows_into(
        &self,
        from: &SessionId,
        windows: &[WindowId],
        to: &SessionId,
        place: &Place,
    ) -> Result<()> {
        let mut windows = windows.to_vec();
        let mut ids: Vec<_> = windows.iter_mut().map(|window| &mut window.0).collect();
        let view = self.session_with(from, &mut ids)?;
        self.session(to)?;
        let mut moved = Vec::new();
        for id in &windows {
            let window = view.window(id).ok_or(Error::Unknown("window"))?;
            main_layout(window)?;
            moved.push(window);
        }
        self.chained([from, to], |chain| {
            chain.repair().focus_again([from, to])?;
            if from != to {
                for window in &moved {
                    chain.move_to_session(from, Window::clone(window), to, None, false)?;
                    let next = next_window(&view, &window.id);
                    chain
                        .repair()
                        .transfer_back(to, &window.id, from, next.as_ref())?;
                }
            }
            // Each one goes next to the anchor, and pushes the ones before it away.
            let mut order = moved.clone();
            if place.side == Side::After {
                order.reverse();
            }
            for window in order {
                chain.put_window(to, window, place)?;
            }
            let last = moved.last();
            match last.and_then(|window| window.focused_block.as_ref()) {
                Some(focused) => chain.focus_block(to, focused),
                None => Ok(()),
            }
        })
    }

    /// Moves all the blocks of a window to a place in another one.
    fn put_window(&self, session: &SessionId, window: &Window, place: &Place) -> Result<()> {
        let layout = main_layout(window)?;
        // The server closes a window with its last block: a stand-in keeps it until the end of the
        // chain, for what has to come back.
        let beside = Place {
            anchor: Anchor::Block(first(layout).clone()),
            direction: Direction::Horizontal,
            side: Side::After,
            ratio: 0.5,
        };
        let keeper = self.stand_in_at(session, &beside)?;
        let repair = self.repair();
        for layer in &window.layers {
            if let Some(layout) = &layer.layout {
                let bounds = (!layer.is_tiled()).then_some(layer.bounds);
                repair.put_layout_back(session, layout, bounds, &keeper)?;
            }
        }
        repair.drop_stand_in(session, &keeper)?;

        self.put(session, first(layout), place)?;
        for (block, place) in rebuild(layout) {
            self.put(session, &block, &place)?;
        }
        // The floating panes have no place in a layout: they become a part of it.
        for block in window.blocks() {
            if !layout.blocks().contains(&&block.id) {
                self.put(session, &block.id, place)?;
            }
        }
        Ok(())
    }

    /// Builds a layout again in the window of `beside`, wherever its blocks are in the session.
    /// With `bounds` it is the one of a floating layer.
    fn put_layout_back(
        &self,
        session: &SessionId,
        layout: &Node,
        bounds: Option<Rect>,
        beside: &BlockId,
    ) -> Result<()> {
        self.put_beside(session, first(layout), beside)?;
        if let Some(bounds) = bounds {
            self.float_back(session, first(layout), bounds)?;
        }
        for (block, place) in rebuild(layout) {
            self.put(session, &block, &place)?;
        }
        Ok(())
    }

    /// Moves a block to a place in a window of its session.
    fn put(&self, session: &SessionId, block: &BlockId, place: &Place) -> Result<()> {
        if let Anchor::Block(beside) = &place.anchor {
            let (direction, side) = (place.direction, place.side);
            return self.move_block_sharing(session, block, beside, direction, side, place.ratio);
        }
        // The server only moves a block beside a block: a stand-in opens the place.
        let beside = self.stand_in_at(session, place)?;
        self.put_beside(session, block, &beside)?;
        self.drop_stand_in(session, &beside)
    }

    fn put_beside(&self, session: &SessionId, block: &BlockId, beside: &BlockId) -> Result<()> {
        let half = Direction::Horizontal;
        self.move_block_sharing(session, block, beside, half, Side::After, 0.5)
    }

    /// Makes a layer again for a block that had one.
    fn float_back(&self, session: &SessionId, block: &BlockId, bounds: Rect) -> Result<()> {
        let payload = json!({"session_id": session, "block_id": block, "bounds": bounds});
        self.act(session, None, "session.float_block", payload)
    }

    /// Gives a block a window of its own at the end of its session, if it shares one.
    ///
    /// The server only makes windows around new blocks: a stand-in opens the window. Returns the
    /// window as it is then: the state can show it later, or already with another id.
    fn take_out(&self, session: &SessionId, origin: &Origin, focus: bool) -> Result<Window> {
        if origin.is_alone() {
            return Ok(origin.window.clone());
        }
        let block = &origin.pane.id;
        let (window, beside) = self.new_window(session, &stand_in(), focus)?;
        self.put_beside(session, block, &beside)?;
        self.repair().put_back(session, block, &origin.home)?;
        self.drop_stand_in(session, &beside)?;
        Ok(self.window_of_one(window, origin.pane.clone()))
    }

    fn put_back(&self, session: &SessionId, block: &BlockId, home: &Home) -> Result<()> {
        match home {
            Home::Alone => Ok(()),
            Home::Beside(place) => self.put(session, block, place),
            Home::Layer { other, bounds } => {
                self.put_beside(session, block, other)?;
                self.float_back(session, block, *bounds)
            }
        }
    }

    fn stand_in_at(&self, session: &SessionId, place: &Place) -> Result<BlockId> {
        let split = NewSplit {
            anchor: place.anchor.clone(),
            direction: place.direction,
            side: place.side,
            ratio: place.ratio,
            block: stand_in(),
            focus: false,
        };
        self.split(session, &split)
    }

    fn drop_stand_in(&self, session: &SessionId, block: &BlockId) -> Result<()> {
        let closed = self.anyway().close_block(session, block, Duration::ZERO);
        closed.map(drop)
    }

    /// Undoes a `transfer_window`. The state may show that window no more: only the server knows.
    fn transfer_back(
        &self,
        from: &SessionId,
        window: &WindowId,
        to: &SessionId,
        before: Option<&WindowId>,
    ) -> Result<()> {
        let mut payload = json!({
            "session_id": from, "window_id": window, "to_session_id": to, "focus": false,
        });
        if let Some(before) = before {
            payload["before_window_id"] = before.as_str().into();
        }
        let mut op = self.op("session.transfer_window", payload);
        op.to_session = Some(to.clone());
        self.act_op(from, None, op)
    }

    /// Gives the focus back to the blocks that have it now. Goes first, to be done last.
    fn focus_again(&self, sessions: [&SessionId; 2]) -> Result<()> {
        for session in sessions {
            let view = self.session(session).ok();
            let window = view.as_ref().and_then(|view| view.active());
            if let Some(block) = window.and_then(|window| window.focused_block.as_ref()) {
                self.focus_block(session, block)?;
            }
        }
        Ok(())
    }
}

/// The server closes a block when its program ends well: this one must outlast the carry, also over
/// a cut. One that is forgotten goes away by itself.
fn stand_in() -> BlockSpec {
    BlockSpec::command(&["sleep", "600"])
}

/// The tiled one, or the one of the first floating layer when there are only floating panes.
fn main_layout(window: &Window) -> Result<&Node> {
    let mut layouts = window
        .layers
        .iter()
        .filter_map(|layer| layer.layout.as_ref());
    layouts.next().ok_or(Error::Unknown("window"))
}
