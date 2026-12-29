//! Changes shown before the server confirms them.
//!
//! A change is applied again on each new view until the server has it, so applying one that the
//! view already includes must do nothing.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::ids::*;
use crate::layout::{Anchor, Place};
use crate::view::{Block, Layer, Rect, Session, Window, default_label};

#[derive(Clone, Debug)]
pub(crate) enum Change {
    FocusBlock(BlockId),
    FocusWindow(WindowId),
    /// `known` holds the blocks that were there before, to recognize the new one in a view that
    /// comes before the answer.
    Split {
        place: Place,
        split: SplitId,
        block: Box<Block>,
        focus: bool,
        known: HashSet<BlockId>,
    },
    NewWindow {
        window: Box<Window>,
        focus: bool,
        known: HashSet<WindowId>,
    },
    CloseBlock(BlockId),
    CloseWindow(WindowId),
    Zoom {
        block: BlockId,
        on: bool,
    },
    Ratio {
        split: SplitId,
        ratio: f64,
    },
    MoveBlock {
        block: BlockId,
        place: Place,
        split: SplitId,
    },
    /// `first` came before `second` when the swap was asked: that tells whether it is done.
    Swap {
        first: BlockId,
        second: BlockId,
    },
    MoveWindow {
        window: WindowId,
        before: Option<WindowId>,
    },
    /// A window that comes from another session.
    AddWindow {
        window: Box<Window>,
        before: Option<WindowId>,
        focus: bool,
    },
    Float {
        block: BlockId,
        layer: LayerId,
        bounds: Rect,
    },
    /// A floating layer around a new block.
    NewLayer {
        window: WindowId,
        layer: Box<Layer>,
        focus: bool,
        known: HashSet<LayerId>,
    },
    Bounds {
        layer: LayerId,
        bounds: Rect,
    },
    Raise(LayerId),
    Minimize(LayerId),
    Restore(LayerId),
    SessionLabel(String),
    WindowLabel {
        window: WindowId,
        label: String,
    },
    BlockLabel {
        block: BlockId,
        label: String,
    },
}

impl Change {
    /// `recent` holds the focused blocks, oldest first.
    pub fn apply(&self, session: &mut Session, recent: &[BlockId]) {
        match self {
            Change::FocusBlock(block) => session.focus(block),
            Change::FocusWindow(window) => {
                if session.window(window).is_some() {
                    session.active_window = Some(window.clone());
                }
            }
            Change::Split {
                place,
                split,
                block,
                focus,
                known,
            } => {
                let there = session.block(&block.id).is_some()
                    || session
                        .beside(place)
                        .is_some_and(|other| !known.contains(other));
                if !there && session.place((**block).clone(), place, split.clone()) && *focus {
                    session.focus(&block.id);
                }
            }
            Change::NewWindow {
                window,
                focus,
                known,
            } => {
                let there = session
                    .windows
                    .iter()
                    .any(|other| other.id == window.id || !known.contains(&other.id));
                if !there {
                    add_window(session, window, None, *focus);
                }
            }
            Change::CloseBlock(block) => {
                session.remove(block, recent);
            }
            Change::CloseWindow(window) => session.remove_window(window),
            Change::Zoom { block, on } => {
                session.focus(block);
                if let Some(window) = session.active_window.clone()
                    && let Some(window) = session.window_mut(&window)
                    && window.contains(block)
                {
                    window.zoom(block, *on);
                }
            }
            Change::Ratio { split, ratio } => session.set_ratio(split, *ratio),
            Change::MoveBlock {
                block,
                place,
                split,
            } => move_block(session, block, place, split, recent),
            Change::Swap { first, second } => {
                let next = session
                    .blocks()
                    .find(|block| block.id == *first || block.id == *second);
                if next.is_some_and(|block| block.id == *first) {
                    session.swap(first, second);
                }
            }
            Change::MoveWindow { window, before } => {
                let from = session.windows.iter().position(|other| other.id == *window);
                if let Some(from) = from {
                    let window = session.windows.remove(from);
                    session.insert_window(window, before.as_ref());
                }
            }
            Change::AddWindow {
                window,
                before,
                focus,
            } => {
                if session.window(&window.id).is_none() {
                    add_window(session, window, before.as_ref(), *focus);
                }
            }
            Change::Float {
                block,
                layer,
                bounds,
            } => session.float(block, layer, *bounds),
            Change::NewLayer {
                window,
                layer,
                focus,
                known,
            } => {
                let Some(window) = session.window_mut(window) else {
                    return;
                };
                let is_new = |other: &Layer| other.id == layer.id || !known.contains(&other.id);
                if !window.layers.iter().any(is_new) {
                    window.layers.push((**layer).clone());
                    if *focus && let Some(block) = layer.blocks.first() {
                        session.focus(&block.id);
                    }
                }
            }
            Change::Bounds { layer, bounds } => session.set_bounds(layer, *bounds),
            Change::Raise(layer) => session.raise(layer),
            Change::Minimize(layer) => session.minimize(layer, recent),
            Change::Restore(layer) => session.restore(layer, recent),
            Change::SessionLabel(label) => session.label = label.clone(),
            Change::WindowLabel { window, label } => {
                if let Some(window) = session.window_mut(window) {
                    window.label = match label.as_str() {
                        "" => default_label("Window", window.id.as_str()),
                        label => label.to_owned(),
                    };
                }
            }
            Change::BlockLabel { block, label } => {
                if let Some(block) = session.block_mut(block) {
                    block.label = match label.as_str() {
                        "" => default_label("Block", block.id.as_str()),
                        label => label.to_owned(),
                    };
                }
            }
        }
    }

    /// True for a change that makes something new, which is safe to ask twice.
    pub fn creates(&self) -> bool {
        matches!(
            self,
            Change::Split { .. } | Change::NewWindow { .. } | Change::NewLayer { .. }
        )
    }

    /// Puts the server's ids in place of the ones made here.
    pub fn rename(&mut self, names: &Names) {
        match self {
            Change::FocusBlock(block) | Change::CloseBlock(block) => names.fix(&mut block.0),
            Change::FocusWindow(window) | Change::CloseWindow(window) => names.fix(&mut window.0),
            Change::Split {
                place,
                split,
                block,
                known,
                ..
            } => {
                names.fix_place(place);
                names.fix(&mut split.0);
                names.fix(&mut block.id.0);
                *known = known
                    .drain()
                    .map(|mut id| {
                        names.fix(&mut id.0);
                        id
                    })
                    .collect();
            }
            Change::NewWindow { window, known, .. } => {
                names.fix_window(window);
                *known = known
                    .drain()
                    .map(|mut id| {
                        names.fix(&mut id.0);
                        id
                    })
                    .collect();
            }
            Change::AddWindow { window, .. } => names.fix_window(window),
            Change::Zoom { block, .. } | Change::BlockLabel { block, .. } => {
                names.fix(&mut block.0);
            }
            Change::Ratio { split, .. } => names.fix(&mut split.0),
            Change::MoveBlock {
                block,
                place,
                split,
            } => {
                names.fix(&mut block.0);
                names.fix_place(place);
                names.fix(&mut split.0);
            }
            Change::Swap { first, second } => {
                names.fix(&mut first.0);
                names.fix(&mut second.0);
            }
            Change::MoveWindow { window, before } => {
                names.fix(&mut window.0);
                if let Some(before) = before {
                    names.fix(&mut before.0);
                }
            }
            Change::Float { block, layer, .. } => {
                names.fix(&mut block.0);
                names.fix(&mut layer.0);
            }
            Change::NewLayer { window, layer, .. } => {
                names.fix(&mut window.0);
                names.fix_layer(layer);
            }
            Change::Bounds { layer, .. }
            | Change::Raise(layer)
            | Change::Minimize(layer)
            | Change::Restore(layer) => names.fix(&mut layer.0),
            Change::WindowLabel { window, .. } => names.fix(&mut window.0),
            Change::SessionLabel(_) => {}
        }
    }
}

fn add_window(session: &mut Session, window: &Window, before: Option<&WindowId>, focus: bool) {
    session.insert_window(window.clone(), before);
    if focus || session.active_window.is_none() {
        session.active_window = Some(window.id.clone());
    }
}

fn move_block(
    session: &mut Session,
    id: &BlockId,
    place: &Place,
    split: &SplitId,
    recent: &[BlockId],
) {
    let had_focus = session
        .window_of(id)
        .is_some_and(|window| window.focused_block.as_ref() == Some(id));
    let before = session.clone();
    let Some(block) = session.remove(id, recent) else {
        return;
    };
    if !session.place(block, place, split.clone()) {
        *session = before;
        return;
    }
    if had_focus {
        session.focus(id);
    }
}

/// The server's id for each id made here. `None`: the server refused to create it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Names(HashMap<Arc<str>, Option<Arc<str>>>);

impl Names {
    pub fn set(&mut self, pending: &str, real: Option<&str>) {
        self.0.insert(pending.into(), real.map(Arc::from));
    }

    /// `None` while the server has not answered, then its id, or `Some(None)` if it refused.
    pub fn get(&self, id: &str) -> Option<Option<Arc<str>>> {
        self.0.get(id).cloned()
    }

    pub fn fix(&self, id: &mut Arc<str>) {
        if let Some(Some(real)) = self.0.get(id) {
            *id = real.clone();
        }
    }

    pub fn fix_place(&self, place: &mut Place) {
        match &mut place.anchor {
            Anchor::Block(block) => self.fix(&mut block.0),
            Anchor::Split(split) => self.fix(&mut split.0),
        }
    }

    /// The windows made here hold one block.
    fn fix_window(&self, window: &mut Window) {
        self.fix(&mut window.id.0);
        if let Some(block) = &mut window.focused_block {
            self.fix(&mut block.0);
        }
        for layer in &mut window.layers {
            self.fix_layer(layer);
        }
    }

    fn fix_layer(&self, layer: &mut Layer) {
        self.fix(&mut layer.id.0);
        for block in &mut layer.blocks {
            self.fix(&mut block.id.0);
        }
        if let Some(layout) = &mut layer.layout {
            layout.rename(&|id| {
                let mut id = id.clone();
                self.fix(&mut id.0);
                Some(id)
            });
        }
    }
}
