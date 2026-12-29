//! What a tab shows about its panes, wherever it is drawn.

use super::Core;
use super::titles::{self, Title};
use dinorex_ui::Tile;
use gpui::SharedString;
use rex_client::{Block, BlockId, BlockStatus, ProgramState, Window, WindowId};
use std::collections::HashSet;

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
    /// The focused pane first.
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
        blocks.sort_by_key(|block| Some(&block.id) != window.focused_block.as_ref());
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
                .map(|block| titles::tile(block, status(block)))
                .collect(),
            badge: None,
            activity: Activity::None,
            message: None,
        };
        for block in blocks {
            let status = status(block);
            let badge = badge(status, self.seen.contains(&block.id));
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
        titles::title(block, status, &self.shell_titles, &self.home)
    }

    pub fn block_tile(&self, block: &Block) -> Tile {
        let empty = BlockStatus::default();
        let status = self.state.blocks.get(&block.id).map_or(&empty, |s| &**s);
        titles::tile(block, status)
    }
}

fn has(status: &BlockStatus, state: ProgramState) -> bool {
    status.programs.iter().any(|program| program.state == state)
}

fn badge(status: &BlockStatus, seen: bool) -> Option<Badge> {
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

fn activity(status: &BlockStatus) -> Activity {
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

/// The panes whose last result the user has seen. A program that works again makes news again.
#[derive(Default)]
pub struct Seen(HashSet<BlockId>);

impl Seen {
    fn contains(&self, block: &BlockId) -> bool {
        self.0.contains(block)
    }

    pub fn update(&mut self, state: &rex_client::State) {
        self.0.retain(|block| {
            let status = state.blocks.get(block);
            status.is_some_and(|status| has_result(status))
        });
    }

    /// The panes of this window are on screen. True when that changes something.
    pub fn show(&mut self, window: &Window, state: &rex_client::State) -> bool {
        let mut changed = false;
        for block in window.blocks() {
            if state.blocks.get(&block.id).is_some_and(|s| has_result(s)) {
                changed |= self.0.insert(block.id.clone());
            }
        }
        changed
    }
}

fn has_result(status: &BlockStatus) -> bool {
    has(status, ProgramState::Done) || has(status, ProgramState::Error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_client::{Program, Progress};

    fn status(state: ProgramState, progress: Option<u8>) -> BlockStatus {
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
