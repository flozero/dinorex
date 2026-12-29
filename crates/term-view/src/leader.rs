//! Several windows can show a terminal, and it has one size: the one of the view used last.

use std::collections::HashMap;

use gpui::{App, BorrowAppContext, Entity, Global, WeakEntity};
use rex_client::BlockId;

use crate::view::TerminalView;

#[derive(Default)]
struct Leaders(HashMap<BlockId, WeakEntity<TerminalView>>);

impl Global for Leaders {}

pub(crate) fn set_leader(block: &BlockId, view: WeakEntity<TerminalView>, cx: &mut App) {
    cx.update_default_global(|leaders: &mut Leaders, _| {
        leaders.0.retain(|_, view| view.upgrade().is_some());
        leaders.0.insert(block.clone(), view);
    });
}

/// The view the terminal takes its size from. `None` while nobody has used it here.
pub(crate) fn leader(block: &BlockId, cx: &App) -> Option<Entity<TerminalView>> {
    cx.try_global::<Leaders>()?.0.get(block)?.upgrade()
}
