//! The panes of one tab: what each one is made of, and their motion.

use super::Room;
use super::content::{PaneContent, PaneState};
use super::header::{Look, PaneHeader};
use super::layers::Layers;
use super::made::new_ids;
use super::motion::{PaneMotion, Target};
use super::surface::Row;
use crate::hosts;
use crate::workspace::{Named, Workspace};
use dinorex_ui::Metrics;
use gpui::{App, AppContext, Entity, FocusHandle, Window};
use rex_client::{BlockId, Rex, SessionId, Window as Tab, WindowId};
use std::collections::HashMap;

pub struct Pane {
    pub header: Entity<PaneHeader>,
    pub content: Entity<PaneContent>,
}

/// Kept while the tab exists, so that it comes back at once when it is shown again.
pub struct TabPanes {
    pub id: WindowId,
    layers: Layers,
    zoomed: Option<BlockId>,
    /// The zoomed floating pane.
    front: Option<BlockId>,
    panes: HashMap<BlockId, Pane>,
    /// From another tab. They wait here until this one has the layout with them.
    pub arriving: HashMap<BlockId, Pane>,
    /// `None` until the first drawing gives the size.
    pub motion: Option<PaneMotion>,
    moving: bool,
    visible: bool,
    /// The minimized panes, once they are in their capsule.
    asleep: Vec<BlockId>,
}

impl TabPanes {
    pub fn new(id: WindowId, layers: Layers) -> Self {
        Self {
            id,
            layers,
            zoomed: None,
            front: None,
            panes: HashMap::new(),
            arriving: HashMap::new(),
            motion: None,
            moving: false,
            visible: true,
            asleep: Vec::new(),
        }
    }

    pub fn pane(&self, block: &BlockId) -> Option<&Pane> {
        self.panes.get(block)
    }

    /// Gives a pane to another tab of the same session.
    pub fn give(&mut self, block: &BlockId, session: &SessionId, cx: &App) -> Option<Pane> {
        let is_same = |pane: &Pane| pane.content.read(cx).state().session == *session;
        self.pane(block).filter(|pane| is_same(pane))?;
        self.panes.remove(block)
    }

    /// Takes what the server says about the tab now. False when it must wait for an answer, with
    /// everything as before.
    pub fn follow(
        &mut self,
        workspace: &Entity<Workspace>,
        session: &SessionId,
        tab: &Tab,
        layers: &Layers,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let rex = workspace.read(cx).core().read(cx).rex().clone();
        if !self.take_layers(&rex, layers, window, cx) {
            return false;
        }
        self.panes.extend(self.arriving.drain());
        self.zoomed = tab.tiled_zoomed_block.clone();
        let front = tab.zoomed_block.as_ref();
        self.front = front.filter(|block| tab.floats(block)).cloned();

        let alone = tab.blocks().count() < 2;
        let last_tiled = tab.tiled().is_none_or(|layer| layer.blocks.len() < 2);
        for block in layers.blocks() {
            let Some(found) = tab.block(block) else {
                continue;
            };
            let focused = tab.focused_block.as_ref() == Some(block);
            let named = Named::Pane(session.clone(), block.clone());
            let core = workspace.read(cx).core().read(cx);
            let look = Look {
                session: session.clone(),
                block: block.clone(),
                title: core.block_title(found),
                tile: core.block_tile(found),
                focused,
                zoomed: tab.is_zoomed(block),
                floating: tab.floats(block),
                can_float: !last_tiled,
                alone,
                asked: workspace.read(cx).asked_about(&named).is_some(),
                revealed: focused && workspace.read(cx).pane_header.is_on(),
            };
            let state = PaneState {
                session: session.clone(),
                block: block.clone(),
                focused,
                moving: self.moving,
                visible: self.is_seen(block),
                host: hosts::elsewhere(core, session, block, cx),
            };
            match self.panes.get(block) {
                Some(pane) => {
                    pane.header
                        .update(cx, |header, cx| header.set_look(look, cx));
                    pane.content
                        .update(cx, |content, cx| content.set_state(state, window, cx));
                }
                None => {
                    let content =
                        cx.new(|cx| PaneContent::new(workspace.clone(), state, window, cx));
                    let header =
                        cx.new(|cx| PaneHeader::new(workspace.clone(), &content, look, cx));
                    let pane = Pane { content, header };
                    self.panes.insert(block.clone(), pane);
                }
            }
        }
        true
    }

    /// The same for a tab that is not on screen: only drops the panes that are closed. New ones
    /// open when it is shown.
    pub fn follow_hidden(&mut self, rex: &Rex, layers: &Layers, window: &mut Window, cx: &mut App) {
        if !self.take_layers(rex, layers, window, cx) {
            return;
        }
        let blocks = layers.blocks();
        let count = self.panes.len();
        self.panes.retain(|block, _| blocks.contains(&block));
        if self.panes.len() < count {
            // Nobody saw them leave: the tab comes back without them, and without a motion.
            self.motion = None;
        }
    }

    /// Gives the ids of the server to the panes made here. False when an answer is missing.
    fn take_layers(
        &mut self,
        rex: &Rex,
        layers: &Layers,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let [open, wanted] = [&self.layers, layers]
            .map(|layers| -> Vec<BlockId> { layers.blocks().into_iter().cloned().collect() });
        let made = |block: &BlockId| rex.made_block(block);
        let Some(ids) = new_ids(&open, |id| wanted.contains(id), &wanted, made) else {
            return false;
        };
        for (old, new) in &ids {
            self.rename(old, new, window, cx);
        }
        let was_open = |id: &BlockId| open.contains(id) || ids.iter().any(|(_, new)| new == id);
        for block in wanted.iter().filter(|block| !was_open(block)) {
            // Closed, then opened again before it was off the screen: its terminal has ended.
            self.panes.remove(block);
        }
        self.layers = layers.clone();
        true
    }

    /// Goes to the current layers in this room.
    pub fn place(&mut self, room: &Room, row: Row, metrics: &Metrics, animate: bool) {
        let layers = &self.layers;
        let target = Target {
            zoomed: self.zoomed.clone(),
            front: self.front.clone(),
            ..Target::new(layers, row, room.area, room.content_area, metrics)
        };
        match &mut self.motion {
            Some(motion) => motion.go_to(target, animate),
            None => self.motion = Some(PaneMotion::new(target)),
        }
    }

    /// Tells the panes whether they move, and which ones nobody sees. Call it out of a drawing.
    pub fn set_moving(
        &mut self,
        moving: bool,
        asleep: Vec<BlockId>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.moving = moving;
        self.asleep = asleep;
        self.tell_panes(window, cx);
    }

    /// The minimized panes, unless they are still on their way.
    pub fn at_rest(&self, moving: bool) -> Vec<BlockId> {
        let floats = self.layers.floats.iter();
        let minimized = floats.filter(|float| float.is_minimized && !moving);
        let blocks = minimized.flat_map(|float| float.layout.blocks());
        blocks.cloned().collect()
    }

    fn is_seen(&self, block: &BlockId) -> bool {
        self.visible && !self.asleep.contains(block)
    }

    /// Tells the panes whether their tab is the one on screen: hidden terminals cost nothing.
    pub fn set_visible(&mut self, visible: bool, window: &mut Window, cx: &mut App) {
        if self.visible != visible {
            self.visible = visible;
            self.tell_panes(window, cx);
        }
    }

    fn tell_panes(&self, window: &mut Window, cx: &mut App) {
        for (block, pane) in &self.panes {
            pane.content.update(cx, |content, cx| {
                let state = PaneState {
                    moving: self.moving,
                    visible: self.is_seen(block),
                    ..content.state().clone()
                };
                content.set_state(state, window, cx);
            });
        }
    }

    /// Where the keys go: the terminal of the focused pane.
    pub fn keyboard(&self, tab: &Tab, cx: &App) -> Option<FocusHandle> {
        let pane = self.pane(tab.focused_block.as_ref()?)?;
        pane.content.read(cx).focus_handle(cx)
    }

    pub fn is_told(&self, moving: bool, asleep: &[BlockId]) -> bool {
        self.moving == moving && self.asleep == asleep
    }

    pub fn layers(&self) -> &Layers {
        &self.layers
    }

    /// Drops the closed panes that have left the screen.
    pub fn drop_gone(&mut self) {
        let Some(motion) = &self.motion else { return };
        self.panes.retain(|block, _| motion.has(block));
    }

    fn rename(&mut self, old: &BlockId, new: &BlockId, window: &mut Window, cx: &mut App) {
        if let Some(motion) = &mut self.motion {
            motion.rename(old, new);
        }
        if let Some(pane) = self.panes.remove(old) {
            pane.content.update(cx, |content, cx| {
                let state = PaneState {
                    block: new.clone(),
                    ..content.state().clone()
                };
                content.set_state(state, window, cx);
            });
            self.panes.insert(new.clone(), pane);
        }
    }
}
