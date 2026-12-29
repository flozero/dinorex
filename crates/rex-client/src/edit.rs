//! Edits of a session's view, following the rules the server documents.

use crate::ids::*;
use crate::layout::Place;
use crate::view::{Block, Content, Layer, Node, Session, Side, Split, Window};

impl Session {
    pub(crate) fn window_mut(&mut self, id: &WindowId) -> Option<&mut Window> {
        self.windows.iter_mut().find(|window| window.id == *id)
    }

    fn window_of_mut(&mut self, block: &BlockId) -> Option<&mut Window> {
        let id = self.window_of(block)?.id.clone();
        self.window_mut(&id)
    }

    pub(crate) fn block_mut(&mut self, id: &BlockId) -> Option<&mut Block> {
        let layer = self.window_of_mut(id)?.layer_of_mut(id)?;
        layer.blocks.iter_mut().find(|block| block.id == *id)
    }

    /// Focuses the block and shows its window.
    pub(crate) fn focus(&mut self, block: &BlockId) {
        let Some(window) = self.window_of_mut(block) else {
            return;
        };
        window.focus(block);
        self.active_window = Some(window.id.clone());
    }

    /// Takes the block out of its window. A window left empty goes too. When the block had focus,
    /// focus goes to the block of that window used last: `recent` is oldest first.
    pub(crate) fn remove(&mut self, id: &BlockId, recent: &[BlockId]) -> Option<Block> {
        let window = self.window_of_mut(id)?;
        let window_id = window.id.clone();
        let block = window.take(id)?;
        if window.blocks().next().is_none() {
            self.remove_window(&window_id);
        } else if window.focused_block.as_ref() == Some(id) {
            let visible = window.last_visible(recent, None);
            // With only minimized blocks left, focus shows one of them again.
            let used = recent.iter().rev().find(|other| window.contains(other));
            if let Some(next) = visible.or(used.cloned()) {
                window.focus(&next);
            }
        }
        Some(block)
    }

    /// The window after a closed active window becomes active, or the one before if it was last.
    pub(crate) fn remove_window(&mut self, id: &WindowId) {
        let Some(at) = self.windows.iter().position(|window| window.id == *id) else {
            return;
        };
        self.windows.remove(at);
        if self.active_window.as_ref() == Some(id) {
            let next = self.windows.get(at).or(self.windows.last());
            self.active_window = next.map(|window| window.id.clone());
        }
    }

    /// Puts the window just before another one, or at the end.
    pub(crate) fn insert_window(&mut self, window: Window, before: Option<&WindowId>) {
        let at = self
            .windows
            .iter()
            .position(|other| Some(&other.id) == before);
        self.windows
            .insert(at.unwrap_or(self.windows.len()), window);
    }

    /// Puts the block beside an anchor that is in any window. False when the anchor is gone.
    pub(crate) fn place(&mut self, block: Block, place: &Place, split: SplitId) -> bool {
        for window in &mut self.windows {
            for layer in &mut window.layers {
                let Some(layout) = &mut layer.layout else {
                    continue;
                };
                if layout.insert(place, split.clone(), Node::leaf(block.id.clone())) {
                    layer.blocks.push(block);
                    layer.tidy();
                    return true;
                }
            }
        }
        false
    }

    pub(crate) fn swap(&mut self, first: &BlockId, second: &BlockId) {
        let (Some(one), Some(two)) = (self.block(first).cloned(), self.block(second).cloned())
        else {
            return;
        };
        let other = |id: &BlockId| {
            if id == first {
                Some(second.clone())
            } else if id == second {
                Some(first.clone())
            } else {
                None
            }
        };
        let focused = self
            .active()
            .and_then(|window| window.focused_block.clone())
            .filter(|id| id == first || id == second);
        for window in &mut self.windows {
            let same_window = window.contains(first) && window.contains(second);
            for layer in &mut window.layers {
                if let Some(layout) = &mut layer.layout {
                    layout.rename(&other);
                }
                for block in &mut layer.blocks {
                    if block.id == *first {
                        *block = two.clone();
                    } else if block.id == *second {
                        *block = one.clone();
                    }
                }
            }
            // In one window, focus follows the block. Between two, each window keeps its place.
            if !same_window && let Some(focus) = window.focused_block.as_ref().and_then(other) {
                window.focused_block = Some(focus);
            }
        }
        if let Some(focused) = focused {
            self.focus(&focused);
        }
    }

    pub(crate) fn set_ratio(&mut self, split: &SplitId, ratio: f64) {
        for window in &mut self.windows {
            for layer in &mut window.layers {
                if let Some(layout) = &mut layer.layout {
                    layout.set_ratio(split, ratio);
                    layout.lay_out(layer.bounds);
                }
            }
        }
    }

    /// The block already on that side of the anchor, if the anchor is split that way.
    pub(crate) fn beside(&self, place: &Place) -> Option<&BlockId> {
        for window in &self.windows {
            for layer in &window.layers {
                let found = layer.layout.as_ref().and_then(|node| node.beside(place));
                if found.is_some() {
                    return found;
                }
            }
        }
        None
    }

    pub(crate) fn split(&self, id: &SplitId) -> Option<&Split> {
        for window in &self.windows {
            for layer in &window.layers {
                let found = layer.layout.as_ref().and_then(|node| node.split(id));
                if found.is_some() {
                    return found;
                }
            }
        }
        None
    }
}

impl Window {
    pub(crate) fn contains(&self, block: &BlockId) -> bool {
        self.block(block).is_some()
    }

    /// The block after this one in layout order, or the one before. Minimized ones do not count.
    pub(crate) fn step(&self, from: &BlockId, forward: bool, wrap: bool) -> Option<&BlockId> {
        let visible = self.layers.iter().filter(|layer| !layer.is_minimized());
        let blocks: Vec<&BlockId> = visible
            .flat_map(|layer| &layer.blocks)
            .map(|block| &block.id)
            .collect();
        let at = blocks.iter().position(|id| *id == from)?;
        let last = blocks.len() - 1;
        let to = match (forward, wrap) {
            (true, true) if at == last => 0,
            (false, true) if at == 0 => last,
            (true, _) => at + 1,
            (false, _) => at.checked_sub(1)?,
        };
        blocks.get(to).copied()
    }

    fn layer_of_mut(&mut self, block: &BlockId) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|layer| layer.contains(block))
    }

    /// The zoom of the layout ends when another block of the layout takes focus. The zoom of a
    /// floating layer ends when any other block does. A minimized layer shows again.
    pub(crate) fn focus(&mut self, block: &BlockId) {
        if let Some(layer) = self.layer_of_mut(block) {
            layer.state = None;
        }
        let in_layout = self.tiled().is_some_and(|layer| layer.contains(block));
        if in_layout && self.tiled_zoomed_block.as_ref() != Some(block) {
            self.tiled_zoomed_block = None;
        }
        let zoomed = self.tiled_zoomed_block.as_ref() == Some(block)
            || (!in_layout && self.zoomed_block.as_ref() == Some(block));
        self.zoomed_block = zoomed.then(|| block.clone());
        self.focused_block = Some(block.clone());
    }

    pub(crate) fn zoom(&mut self, block: &BlockId, on: bool) {
        let in_layout = self.tiled().is_some_and(|layer| layer.contains(block));
        let zoomed = on.then(|| block.clone());
        if in_layout {
            self.tiled_zoomed_block = zoomed.clone();
        }
        self.zoomed_block = zoomed;
    }

    pub(crate) fn take(&mut self, id: &BlockId) -> Option<Block> {
        let layer = self.layer_of_mut(id)?;
        let at = layer.blocks.iter().position(|block| block.id == *id)?;
        let block = layer.blocks.remove(at);
        layer.layout = layer.layout.take().and_then(|layout| layout.without(id));
        layer.tidy();
        self.layers
            .retain(|layer| layer.is_tiled() || layer.layout.is_some());
        if self.zoomed_block.as_ref() == Some(id) {
            self.zoomed_block = None;
        }
        if self.tiled_zoomed_block.as_ref() == Some(id) {
            self.tiled_zoomed_block = None;
        }
        Some(block)
    }
}

impl Layer {
    /// Places everything again and keeps `blocks` in layout order.
    pub(crate) fn tidy(&mut self) {
        let Some(layout) = &mut self.layout else {
            return;
        };
        layout.lay_out(self.bounds);
        let order = layout.blocks();
        self.blocks
            .sort_by_key(|block| order.iter().position(|id| **id == block.id));
    }
}

impl Node {
    fn beside(&self, place: &Place) -> Option<&BlockId> {
        let Content::Split(split) = &self.content else {
            return None;
        };
        let (anchor, other) = match place.side {
            Side::Before => (&split.after, &split.before),
            Side::After => (&split.before, &split.after),
        };
        if split.direction == place.direction
            && anchor.is(&place.anchor)
            && let Content::Block(block) = &other.content
        {
            return Some(block);
        }
        let found = split.before.beside(place);
        found.or_else(|| split.after.beside(place))
    }
}
