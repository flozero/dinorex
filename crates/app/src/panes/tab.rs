//! The panes of one tab: what each one is made of, and their motion.

use super::Room;
use super::content::{PaneState, content};
use super::header::{Look, PaneHeader};
use super::motion::{PaneMotion, Target};
use super::places::{Places, Sizes};
use crate::workspace::{Named, Workspace};
use gpui::{AnyView, App, AppContext, Entity};
use rex_client::{BlockId, Content, Node, SessionId, Window, WindowId};
use std::collections::HashMap;

pub struct Pane {
    pub state: Entity<PaneState>,
    pub header: Entity<PaneHeader>,
    pub content: AnyView,
}

/// Kept while the tab exists, so that it comes back at once when it is shown again.
pub struct TabPanes {
    pub id: WindowId,
    layout: Node,
    zoomed: Option<BlockId>,
    panes: HashMap<BlockId, Pane>,
    /// `None` until the first drawing gives the size.
    pub motion: Option<PaneMotion>,
    moving: bool,
}

impl TabPanes {
    pub fn new(id: WindowId, layout: Node) -> Self {
        Self {
            id,
            layout,
            zoomed: None,
            panes: HashMap::new(),
            motion: None,
            moving: false,
        }
    }

    pub fn pane(&self, block: &BlockId) -> Option<&Pane> {
        self.panes.get(block)
    }

    /// Takes what the server says about the tab now.
    pub fn follow(
        &mut self,
        workspace: &Entity<Workspace>,
        session: &SessionId,
        tab: &Window,
        layout: &Node,
        cx: &mut App,
    ) {
        for (old, new) in renamed(&self.layout, layout) {
            self.rename(&old, &new, cx);
        }
        self.layout = layout.clone();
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
                renamed: workspace.read(cx).rename_field(&named).is_some(),
            };
            let state = PaneState {
                session: session.clone(),
                block: block.clone(),
                focused,
                moving: self.moving,
            };
            match self.panes.get(block) {
                Some(pane) => {
                    pane.header
                        .update(cx, |header, cx| header.set_look(look, cx));
                    set_state(&pane.state, state, cx);
                }
                None => {
                    let state = cx.new(|_| state);
                    let pane = Pane {
                        content: content(&state, cx),
                        header: cx.new(|_| PaneHeader::new(workspace.clone(), look)),
                        state,
                    };
                    self.panes.insert(block.clone(), pane);
                }
            }
        }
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
    pub fn set_moving(&mut self, moving: bool, cx: &mut App) {
        self.moving = moving;
        for pane in self.panes.values() {
            let state = PaneState {
                moving,
                ..pane.state.read(cx).clone()
            };
            set_state(&pane.state, state, cx);
        }
    }

    pub fn is_moving(&self) -> bool {
        self.moving
    }

    /// Drops the closed panes that have left the screen.
    pub fn drop_gone(&mut self) {
        let Some(motion) = &self.motion else { return };
        self.panes.retain(|block, _| motion.has(block));
    }

    fn rename(&mut self, old: &BlockId, new: &BlockId, cx: &mut App) {
        if let Some(motion) = &mut self.motion {
            motion.rename(old, new);
        }
        if let Some(pane) = self.panes.remove(old) {
            let state = PaneState {
                block: new.clone(),
                ..pane.state.read(cx).clone()
            };
            set_state(&pane.state, state, cx);
            self.panes.insert(new.clone(), pane);
        }
    }
}

fn set_state(entity: &Entity<PaneState>, state: PaneState, cx: &mut App) {
    if *entity.read(cx) != state {
        entity.update(cx, |old, cx| {
            *old = state;
            cx.notify();
        });
    }
}

/// The panes that had an id made here and now have the server's: the new one is at the same place
/// of the layout. The server's own news about it can come later than the layout.
fn renamed(old: &Node, new: &Node) -> Vec<(BlockId, BlockId)> {
    let known = old.blocks();
    let mut pairs = Vec::new();
    pair(old, new, &mut pairs);
    pairs.retain(|(old, new)| old.is_pending() && !new.is_pending() && !known.contains(&new));
    pairs
}

fn pair(old: &Node, new: &Node, pairs: &mut Vec<(BlockId, BlockId)>) {
    match (&old.content, &new.content) {
        (Content::Block(old), Content::Block(new)) => pairs.push((old.clone(), new.clone())),
        (Content::Split(old), Content::Split(new)) => {
            pair(&old.before, &new.before, pairs);
            pair(&old.after, &new.after, pairs);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::super::places::tests::{block, split};
    use super::*;
    use rex_client::Direction::Horizontal;

    #[test]
    fn a_pane_made_here_is_known_again_under_the_servers_id() {
        let old = split("s", Horizontal, 0.5, block("a"), block("pending:block:1"));
        let new = split("s", Horizontal, 0.5, block("a"), block("real"));
        let expected = (BlockId::new("pending:block:1"), BlockId::new("real"));
        assert_eq!(renamed(&old, &new), [expected]);
        assert_eq!(renamed(&new, &new), []);
        // Refused by the server: only the old pane is left.
        assert_eq!(renamed(&old, &block("a")), []);
    }
}
