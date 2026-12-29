//! The types of blocks: what each one is called, how it looks, and what a pane can show of it.

use super::programs::{SHELL, UNKNOWN};
use dinorex_ui::{Glyph, Tile};
use gpui::SharedString;
use rex_client::{Block, BlockType, Catalog, Needs, SHELL_FLAVOR};

pub const BROWSER: &str = "com.superlogical.fs.browser";
pub const VIEWER: &str = "com.superlogical.viewer.file";
pub const WELCOME: &str = "com.superlogical.onboarding.onboarding";

const PLUGIN: Tile = Tile::new(Glyph::Blocks, 0x7a5cc9);

/// Our own words for the types that people meet most. The server names the others.
fn own_title(flavor: &str) -> Option<&'static str> {
    Some(match flavor {
        SHELL_FLAVOR => "Terminal",
        BROWSER => "Files",
        VIEWER => "Viewer",
        WELCOME => "Welcome",
        _ => return None,
    })
}

/// The name of a type in a list.
pub fn type_title(kind: &BlockType) -> SharedString {
    match own_title(&kind.flavor) {
        Some(title) => title.into(),
        None if kind.title.trim().is_empty() => kind.flavor.clone().into(),
        None => kind.title.trim().to_owned().into(),
    }
}

/// The name of the type of a block, also when the server does not have this type any more.
pub fn title(block: &Block, catalog: &Catalog) -> SharedString {
    if let Some(title) = own_title(&block.flavor) {
        return title.into();
    }
    match catalog.block_type(&block.flavor) {
        Some(kind) => type_title(kind),
        None => block.label.clone().into(),
    }
}

pub fn tile(flavor: &str, catalog: &Catalog) -> Tile {
    match flavor {
        SHELL_FLAVOR => return SHELL,
        BROWSER => return Tile::new(Glyph::Files, 0x3b7dd8),
        VIEWER => return Tile::new(Glyph::Document, 0x2f8f83),
        WELCOME => return Tile::new(Glyph::Sparkles, 0xc9803a),
        _ => {}
    }
    match catalog.block_type(flavor) {
        Some(kind) if kind.plugin.is_some() => PLUGIN,
        _ => UNKNOWN,
    }
}

/// Whether a pane can show blocks of this type.
pub fn has_window(kind: &BlockType) -> bool {
    matches!(kind.needs, Needs::Terminal | Needs::Welcome)
}

/// What a block needs. A new one does not say it yet, but its type does.
pub fn needs(block: &Block, catalog: &Catalog) -> Needs {
    match (&block.ui, catalog.block_type(&block.flavor)) {
        (None, _) if block.flavor == SHELL_FLAVOR => Needs::Terminal,
        (None, Some(kind)) => kind.needs,
        _ => block.needs(),
    }
}
