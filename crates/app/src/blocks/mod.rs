//! Blocks of any type: the ones of Rex, of plugins and of `init.lua`.
//!
//! [`crate::core::kinds`] says how each type looks, and `panes/content.rs` draws it.

mod new_page;
pub mod on_host;

pub use new_page::NewBlock;

use crate::actions::Args;
use crate::core::kinds;
use crate::remote;
use crate::workspace::Workspace;
use gpui::{App, Context, Window};
use rex_client::{BlockId, BlockSpec, SHELL_FLAVOR, Toward};
use serde_json::Value;

/// Where a new block goes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Place {
    #[default]
    Tab,
    Side(Toward),
    /// Beside the pane, where there is more room.
    BestSide,
}

impl Place {
    pub const NAMES: &[&str] = &["tab", "right", "down", "left", "up", "auto"];

    fn read(name: &str) -> Self {
        match name {
            "right" => Self::Side(Toward::Right),
            "down" => Self::Side(Toward::Down),
            "left" => Self::Side(Toward::Left),
            "up" => Self::Side(Toward::Up),
            "auto" => Self::BestSide,
            _ => Self::Tab,
        }
    }
}

/// A block of this type, in the folder of a pane.
fn spec(flavor: &str, beside: Option<&BlockId>, w: &Workspace, cx: &App) -> BlockSpec {
    let core = w.core().read(cx);
    if flavor == SHELL_FLAVOR {
        return core.shell_beside(beside, cx);
    }
    let mut spec = BlockSpec::new(flavor);
    if flavor == kinds::BROWSER
        && let Some(folder) = beside.and_then(|block| core.folder(block))
    {
        spec.options.insert("working_dir".into(), folder.into());
    }
    spec
}

/// Why the action below cannot open this type.
pub fn cannot_open(args: &Args, w: &Workspace, cx: &App) -> Option<&'static str> {
    let place = args.text("where").map(Place::read).unwrap_or_default();
    if w.is_for_one_tab() && place == Place::Tab {
        return Some("This window shows only one tab.");
    }
    let catalog = &w.core().read(cx).state().catalog;
    match catalog.block_type(args.text("type")?) {
        None => Some("The server has no such type of block."),
        Some(kind) if !kinds::has_window(kind) => Some("This type of block has no window."),
        Some(kind) if kind.unavailable.is_some() => Some("This type of block cannot start now."),
        Some(_) => None,
    }
}

pub fn no_actions(_: &Args, w: &Workspace, cx: &App) -> Option<&'static str> {
    let actions = remote::block_actions(w, cx);
    actions
        .is_empty()
        .then_some("This block has no actions of its own.")
}

/// Opens a block, with the options of its type.
pub fn open(w: &mut Workspace, args: &Args, _: &mut Window, cx: &mut Context<Workspace>) {
    let Some(flavor) = args.text("type") else {
        return;
    };
    let place = args.text("where").map(Place::read).unwrap_or_default();
    let pane = w.current_pane(cx).map(|(_, pane)| pane);
    let mut spec = spec(flavor, pane.as_ref(), w, cx);
    if let Some(Value::Object(options)) = args.0.get("options") {
        spec.options.extend(options.clone());
    }
    w.open_block(spec, place, cx);
}

impl Workspace {
    /// Opens a block beside the current pane, or in a tab when there is none.
    pub fn open_block(&mut self, spec: BlockSpec, place: Place, cx: &mut Context<Self>) {
        let pane = self.current_pane(cx).filter(|_| place != Place::Tab);
        match (pane, place) {
            (Some((session, pane)), Place::Side(toward)) => {
                self.split_with(&session, &pane, toward, spec, cx)
            }
            (Some((session, pane)), _) => {
                let toward = self.best_side_of(&session, &pane, cx);
                self.split_with(&session, &pane, toward, spec, cx);
            }
            (None, _) => self.open_in_tab(spec, cx),
        }
    }

    /// Opens a tab in the session on screen, or in a new one.
    pub fn open_in_tab(&mut self, spec: BlockSpec, cx: &mut Context<Self>) {
        match self.current_session() {
            Some(session) => {
                self.show_session(&session, cx);
                let core = self.core().clone();
                core.update(cx, |core, cx| core.open_tab(&session, &spec, cx));
            }
            None => self.create_session(None, &spec, cx),
        }
    }
}
