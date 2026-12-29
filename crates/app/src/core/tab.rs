//! What a tab shows about its panes, wherever it is drawn.

use super::titles::{self, Title};
use super::{Core, closing};
use dinorex_ui::Tile;
use gpui::SharedString;
use rex_client::{Block, BlockId, BlockStatus, ProgramState, Window, WindowId};
use std::collections::HashMap;
use std::time::Instant;

/// What the dot on the icon says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Badge {
    Done,
    Error,
    /// A program waits for the user.
    Blocked,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    None,
    Working,
    /// From 0 to 100.
    Progress(u8),
}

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
    /// What a blocked program asks.
    pub message: Option<SharedString>,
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
        };
        for block in blocks {
            let status = status(block);
            let badge = badge(status, self.results.seen(&block.id));
            if badge > tab.badge {
                tab.badge = badge;
                tab.message = match badge {
                    Some(Badge::Blocked) => message(status),
                    _ => None,
                };
            }
            if tab.activity == Activity::None {
                tab.activity = activity(status);
            }
        }
        tab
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

fn has(status: &BlockStatus, state: ProgramState) -> bool {
    status.programs.iter().any(|program| program.state == state)
}

pub fn badge(status: &BlockStatus, seen: bool) -> Option<Badge> {
    if has(status, ProgramState::Blocked) {
        Some(Badge::Blocked)
    } else if seen {
        None
    } else if has(status, ProgramState::Error) {
        Some(Badge::Error)
    } else if has(status, ProgramState::Done) {
        Some(Badge::Done)
    } else {
        None
    }
}

fn message(status: &BlockStatus) -> Option<SharedString> {
    let blocked = |program: &&rex_client::Program| program.state == ProgramState::Blocked;
    let program = status.programs.iter().find(blocked)?;
    let message = program.msg.as_ref().or(program.title.as_ref())?;
    Some(message.trim().replace('\n', " ").into()).filter(|text: &SharedString| !text.is_empty())
}

pub fn activity(status: &BlockStatus) -> Activity {
    let working = |program: &&rex_client::Program| program.state == ProgramState::Working;
    if let Some(program) = status.programs.iter().find(working) {
        return match program.progress {
            Some(progress) => Activity::Progress(progress),
            None => Activity::Working,
        };
    }
    match &status.progress {
        Some(bar) => match (bar.state.as_str(), bar.progress) {
            ("indeterminate", _) | ("set", None) => Activity::Working,
            ("set", Some(progress)) => Activity::Progress(progress),
            _ => Activity::None,
        },
        None => Activity::None,
    }
}

/// The results of programs, until they work again or the pane closes.
#[derive(Default)]
pub struct Results(HashMap<BlockId, Found>);

struct Found {
    since: Instant,
    seen: bool,
}

impl Results {
    fn seen(&self, block: &BlockId) -> bool {
        self.0.get(block).is_some_and(|found| found.seen)
    }

    pub fn get(&self, block: &BlockId) -> Option<closing::Result> {
        let found = self.0.get(block)?;
        Some(closing::Result {
            age: found.since.elapsed(),
            seen: found.seen,
        })
    }

    pub fn update(&mut self, state: &rex_client::State) {
        let has_result = |block: &BlockId| state.blocks.get(block).is_some_and(|s| has_result(s));
        self.0.retain(|block, _| has_result(block));
        for block in state.blocks.keys().filter(|block| has_result(block)) {
            self.0.entry(block.clone()).or_insert_with(|| Found {
                since: Instant::now(),
                seen: false,
            });
        }
    }

    /// The panes of this window are on screen. True when that changes something.
    pub fn show(&mut self, window: &Window) -> bool {
        let mut changed = false;
        for block in window.blocks() {
            if let Some(found) = self.0.get_mut(&block.id) {
                changed |= !std::mem::replace(&mut found.seen, true);
            }
        }
        changed
    }
}

fn has_result(status: &BlockStatus) -> bool {
    has(status, ProgramState::Done) || has(status, ProgramState::Error)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use rex_client::{Program, Progress};

    pub fn status(state: ProgramState, progress: Option<u8>) -> BlockStatus {
        BlockStatus {
            programs: vec![Program {
                id: String::new(),
                state,
                kind: None,
                progress,
                app: None,
                effective_app: None,
                title: None,
                msg: Some("Apply\nchanges?".into()),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn results_are_news_until_seen() {
        let done = status(ProgramState::Done, None);
        assert_eq!(badge(&done, false), Some(Badge::Done));
        assert_eq!(badge(&done, true), None);
    }

    #[test]
    fn a_question_stays_until_it_is_answered() {
        let blocked = status(ProgramState::Blocked, None);
        assert_eq!(badge(&blocked, true), Some(Badge::Blocked));
        assert_eq!(message(&blocked).unwrap(), "Apply changes?");
    }

    #[test]
    fn progress_comes_from_the_program_or_the_terminal() {
        let working = status(ProgramState::Working, Some(40));
        assert_eq!(activity(&working), Activity::Progress(40));
        let bar = BlockStatus {
            progress: Some(Progress {
                state: "indeterminate".into(),
                progress: None,
            }),
            ..Default::default()
        };
        assert_eq!(activity(&bar), Activity::Working);
    }
}
