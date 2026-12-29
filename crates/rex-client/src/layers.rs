//! Edits of the floating layers of a session's view, following the rules the server documents.

use crate::ids::*;
use crate::view::{Layer, Node, Rect, Session, Window};

pub const MINIMIZED: &str = "minimized";

impl Rect {
    /// The same size, or less when it is larger than the window, moved so that it is all inside:
    /// the server refuses a layer that is not.
    pub fn fitted(self) -> Self {
        let (x, w) = fitted(self.x, self.w);
        let (y, h) = fitted(self.y, self.h);
        Self { x, y, w, h }
    }
}

fn fitted(at: f64, size: f64) -> (f64, f64) {
    let size = size.clamp(SMALLEST, 1.0);
    let at = at.clamp(0.0, 1.0 - size);
    // The sum of two rounded numbers can be a hair over 1.
    let size = if at + size > 1.0 { 1.0 - at } else { size };
    (at, size)
}

/// The share of a window that a layer keeps, whatever is asked.
const SMALLEST: f64 = 0.001;

impl Session {
    pub fn layer(&self, id: &LayerId) -> Option<&Layer> {
        self.windows.iter().find_map(|window| window.layer(id))
    }

    pub fn window_of_layer(&self, id: &LayerId) -> Option<&Window> {
        self.windows
            .iter()
            .find(|window| window.layer(id).is_some())
    }

    fn window_of_layer_mut(&mut self, id: &LayerId) -> Option<&mut Window> {
        self.windows
            .iter_mut()
            .find(|window| window.layer(id).is_some())
    }

    /// Takes a block out of the layout. Nothing when it already floats.
    pub(crate) fn float(&mut self, block: &BlockId, layer: &LayerId, bounds: Rect) {
        let Some(id) = self.window_of(block).map(|window| window.id.clone()) else {
            return;
        };
        if let Some(window) = self.window_mut(&id) {
            window.float(block, layer, bounds);
        }
    }

    pub(crate) fn set_bounds(&mut self, id: &LayerId, bounds: Rect) {
        let window = self.window_of_layer_mut(id);
        if let Some(layer) = window.and_then(|window| window.layer_mut(id)) {
            layer.bounds = bounds;
            layer.tidy();
        }
    }

    pub(crate) fn raise(&mut self, id: &LayerId) {
        if let Some(window) = self.window_of_layer_mut(id) {
            window.raise(id);
        }
    }

    /// Hides a layer. When it has focus, the visible block used last gets it: `recent` is oldest
    /// first. The last visible layer of a window stays.
    pub(crate) fn minimize(&mut self, id: &LayerId, recent: &[BlockId]) {
        let Some(window) = self.window_of_layer_mut(id) else {
            return;
        };
        let has_focus = window.focused_layer().is_some_and(|layer| layer.id == *id);
        let next = window.last_visible(recent, Some(id));
        let Some(next) = next else {
            return;
        };
        if let Some(layer) = window.layer_mut(id) {
            layer.state = Some(MINIMIZED.into());
        }
        if has_focus {
            window.focus(&next);
        }
    }

    /// Shows a layer in front, with focus on its block used last, and shows its window.
    pub(crate) fn restore(&mut self, id: &LayerId, recent: &[BlockId]) {
        let Some(window) = self.window_of_layer_mut(id) else {
            return;
        };
        window.raise(id);
        let Some(layer) = window.layer_mut(id) else {
            return;
        };
        layer.state = None;
        let used = recent.iter().rev().find(|block| layer.contains(block));
        let first = layer.blocks.first().map(|block| &block.id);
        if let Some(block) = used.or(first).cloned() {
            self.focus(&block);
        }
    }
}

impl Window {
    pub fn layer(&self, id: &LayerId) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.id == *id)
    }

    pub fn layer_of(&self, block: &BlockId) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.contains(block))
    }

    /// The floating layers from back to front, with the minimized ones.
    pub fn floating(&self) -> impl DoubleEndedIterator<Item = &Layer> {
        self.layers.iter().filter(|layer| !layer.is_tiled())
    }

    /// Whether the block is in a floating layer.
    pub fn floats(&self, block: &BlockId) -> bool {
        self.floating().any(|layer| layer.contains(block))
    }

    /// The zoomed pane that hides this one, or is it: each zoom only concerns the layout or the
    /// floating panes.
    pub fn zoomed_with(&self, block: &BlockId) -> Option<&BlockId> {
        match self.floats(block) {
            true => self
                .zoomed_block
                .as_ref()
                .filter(|zoomed| self.floats(zoomed)),
            false => self.tiled_zoomed_block.as_ref(),
        }
    }

    pub fn is_zoomed(&self, block: &BlockId) -> bool {
        self.zoomed_with(block) == Some(block)
    }

    /// Whether the pane is on screen with its tab: not minimized, nor behind a zoomed one.
    pub fn is_visible(&self, block: &BlockId) -> bool {
        let is_minimized = self.layer_of(block).is_none_or(Layer::is_minimized);
        let front = self.zoomed_block.as_ref();
        let front = front.filter(|front| self.floats(front));
        let is_behind = |zoomed: &BlockId| zoomed != block;
        !is_minimized && !front.or(self.zoomed_with(block)).is_some_and(is_behind)
    }

    fn focused_layer(&self) -> Option<&Layer> {
        self.layer_of(self.focused_block.as_ref()?)
    }

    fn layer_mut(&mut self, id: &LayerId) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|layer| layer.id == *id)
    }

    /// The block that focus goes to when it leaves: the visible one used last, or the first.
    pub(crate) fn last_visible(
        &self,
        recent: &[BlockId],
        without: Option<&LayerId>,
    ) -> Option<BlockId> {
        let is_visible = |layer: &&Layer| !layer.is_minimized() && Some(&layer.id) != without;
        let visible: Vec<&Layer> = self.layers.iter().filter(is_visible).collect();
        let is_there = |block: &&BlockId| visible.iter().any(|layer| layer.contains(block));
        let used = recent.iter().rev().find(is_there);
        let first = visible.iter().find_map(|layer| layer.blocks.first());
        used.or(first.map(|block| &block.id)).cloned()
    }

    fn float(&mut self, block: &BlockId, id: &LayerId, bounds: Rect) {
        if self.floats(block) {
            return;
        }
        let Some(taken) = self.take(block) else {
            return;
        };
        // `take` ends the zoom, as the server does.
        self.layers.push(Layer::floating(id.clone(), taken, bounds));
    }

    fn raise(&mut self, id: &LayerId) {
        let at = self.layers.iter().position(|layer| layer.id == *id);
        if let Some(at) = at
            && !self.layers[at].is_tiled()
        {
            let layer = self.layers.remove(at);
            self.layers.push(layer);
        }
    }
}

impl Layer {
    /// A layer in front, with one block.
    pub(crate) fn floating(id: LayerId, block: crate::view::Block, bounds: Rect) -> Self {
        let mut layer = Layer {
            id,
            kind: "floating".into(),
            bounds,
            state: None,
            layout: Some(Node::leaf(block.id.clone())),
            blocks: vec![block],
        };
        layer.tidy();
        layer
    }
}
