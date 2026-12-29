//! The panes of one tab: what each one is made of, and their motion.

use super::Room;
use super::content::{PaneContent, PaneState};
use super::header::{Look, PaneHeader};
use super::made::new_ids;
use super::motion::{PaneMotion, Target};
use super::places::{Places, Sizes};
use crate::workspace::{Named, Workspace};
use gpui::{App, AppContext, Entity, FocusHandle, Window};
use rex_client::{BlockId, Node, Rex, SessionId, Window as Tab, WindowId};
use std::collections::HashMap;

pub struct Pane {
    pub header: Entity<PaneHeader>,
    pub content: Entity<PaneContent>,
}

/// Kept while the tab exists, so that it comes back at once when it is shown again.
pub struct TabPanes {
    pub id: WindowId,
    layout: Node,
    zoomed: Option<BlockId>,
    panes: HashMap<BlockId, Pane>,
    /// From another tab. They wait here until this one has the layout with them.
    pub arriving: HashMap<BlockId, Pane>,
    /// `None` until the first drawing gives the size.
    pub motion: Option<PaneMotion>,
    moving: bool,
    visible: bool,
}

impl TabPanes {
    pub fn new(id: WindowId, layout: Node) -> Self {
        Self {
            id,
            layout,
            zoomed: None,
            panes: HashMap::new(),
            arriving: HashMap::new(),
            motion: None,
            moving: false,
            visible: true,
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
        layout: &Node,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let rex = workspace.read(cx).core().read(cx).rex().clone();
        if !self.take_layout(&rex, layout, window, cx) {
            return false;
        }
        self.panes.extend(self.arriving.drain());
        // The zoom of a floating pane does not concern the layout.
        self.zoomed = tab.tiled_zoomed_block.clone();

        let alone = tab.blocks().count() < 2;
        for block in layout.blocks() {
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
                zoomed: self.zoomed.as_ref() == Some(block),
                alone,
                asked: workspace.read(cx).asked_about(&named).is_some(),
                revealed: focused && workspace.read(cx).pane_header.is_on(),
            };
            let state = PaneState {
                session: session.clone(),
                block: block.clone(),
                focused,
                moving: self.moving,
                visible: self.visible,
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
                    let header = cx.new(|cx| PaneHeader::new(workspace.clone(), look, cx));
                    let pane = Pane { content, header };
                    self.panes.insert(block.clone(), pane);
                }
            }
        }
        true
    }

    /// The same for a tab that is not on screen: only drops the panes that are closed. New ones
    /// open when it is shown.
    pub fn follow_hidden(&mut self, rex: &Rex, layout: &Node, window: &mut Window, cx: &mut App) {
        if !self.take_layout(rex, layout, window, cx) {
            return;
        }
        let blocks = layout.blocks();
        let count = self.panes.len();
        self.panes.retain(|block, _| blocks.contains(&block));
        if self.panes.len() < count {
            // Nobody saw them leave: the tab comes back without them, and without a motion.
            self.motion = None;
        }
    }

    /// Gives the ids of the server to the panes made here. False when an answer is missing.
    fn take_layout(&mut self, rex: &Rex, layout: &Node, window: &mut Window, cx: &mut App) -> bool {
        let [open, wanted] = [&self.layout, layout]
            .map(|layout| -> Vec<BlockId> { layout.blocks().into_iter().cloned().collect() });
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
        self.layout = layout.clone();
        true
    }

    /// Goes to the current layout in this room.
    pub fn place(&mut self, room: &Room, sizes: Sizes, animate: bool) {
        let target = Target {
            places: Places::new(&self.layout, room.area, sizes),
            contents: Places::new(&self.layout, room.content_area, sizes),
            layout: self.layout.clone(),
            area: room.area,
            content_area: room.content_area,
            zoomed: self.zoomed.clone(),
        };
        match &mut self.motion {
            Some(motion) => motion.go_to(target, animate),
            None => self.motion = Some(PaneMotion::new(target)),
        }
    }

    /// Tells the panes whether they move. Call it out of a drawing.
    pub fn set_moving(&mut self, moving: bool, window: &mut Window, cx: &mut App) {
        self.moving = moving;
        self.tell_panes(window, cx);
    }

    /// Tells the panes whether their tab is the one on screen: hidden terminals cost nothing.
    pub fn set_visible(&mut self, visible: bool, window: &mut Window, cx: &mut App) {
        if self.visible != visible {
            self.visible = visible;
            self.tell_panes(window, cx);
        }
    }

    fn tell_panes(&self, window: &mut Window, cx: &mut App) {
        for pane in self.panes.values() {
            pane.content.update(cx, |content, cx| {
                let state = PaneState {
                    moving: self.moving,
                    visible: self.visible,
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

    pub fn is_moving(&self) -> bool {
        self.moving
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
