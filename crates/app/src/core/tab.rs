//! What a tab shows about its panes, wherever it is drawn.

use super::Core;
use super::status::{self, Activity, Badge};
use super::titles::{self, Title};
use dinorex_ui::Tile;
use gpui::SharedString;
use rex_client::{Block, BlockId, BlockStatus, Window, WindowId};

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: WindowId,
    /// The same for the whole life of the tab, even before the server has given its id.
    pub key: SharedString,
    pub title: Title,
    /// The pane used last is the first.
    pub tiles: Vec<Tile>,
    pub badge: Option<Badge>,
    pub activity: Activity,
    /// What a program that waits or has failed says.
    pub message: Option<SharedString>,
    pub muted: bool,
}

impl Tab {
    /// A program waits for the user, or has failed.
    pub fn needs_user(&self) -> bool {
        matches!(self.badge, Some(Badge::Blocked | Badge::Failed))
    }
}

impl Core {
    pub fn tab(&self, window: &Window) -> Tab {
        let empty = BlockStatus::default();
        let status = |block: &Block| self.state.blocks.get(&block.id).map_or(&empty, |s| &**s);

        let mut blocks: Vec<&Block> = window.blocks().collect();
        blocks.sort_by_key(|block| self.recent.rank(&window.id, &block.id));
        let title = match (window.custom_label(), blocks.first()) {
            (Some(label), _) if !label.is_empty() => Title {
                text: label.to_owned().into(),
                folder: None,
            },
            (_, Some(block)) => self.block_title(block),
            (_, None) => Title::default(),
        };
        let mut tab = Tab {
            id: window.id.clone(),
            key: self.key(&window.id),
            title,
            tiles: blocks
                .iter()
                .map(|block| titles::tile(block, status(block), &self.state.catalog))
                .collect(),
            badge: None,
            activity: Activity::None,
            message: None,
            muted: self.marks.is_muted(&window.id),
        };
        if !self.shown.tabs {
            return tab;
        }
        for block in blocks {
            let badge = self.badge(&block.id);
            if badge > tab.badge {
                tab.badge = badge;
                tab.message = match badge {
                    Some(Badge::Blocked | Badge::Failed) => {
                        status::message(status(block), self.shown)
                    }
                    _ => None,
                };
            }
            if tab.activity == Activity::None {
                tab.activity = status::activity(status(block), self.shown);
            }
        }
        tab
    }

    /// The dot of a pane.
    pub fn badge(&self, block: &BlockId) -> Option<Badge> {
        let status = self.state.blocks.get(block);
        let badge =
            status.and_then(|status| status::badge(status, self.marks.is_seen(block), self.shown));
        badge.or_else(|| self.marks.is_unread(block).then_some(Badge::Unread))
    }

    pub fn block_title(&self, block: &Block) -> Title {
        let empty = BlockStatus::default();
        let status = self.state.blocks.get(&block.id).map_or(&empty, |s| &**s);
        let catalog = &self.state.catalog;
        titles::title(block, status, catalog, &self.shell_titles, &self.home)
    }

    pub fn block_tile(&self, block: &Block) -> Tile {
        let empty = BlockStatus::default();
        let status = self.state.blocks.get(&block.id).map_or(&empty, |s| &**s);
        titles::tile(block, status, &self.state.catalog)
    }
}
