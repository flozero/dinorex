//! What would be lost, or missed, when a pane closes.

use super::Core;
use super::status::{Activity, Badge, Shown, activity, badge};
use super::titles;
use dinorex_ui::{Settings, Tile};
use gpui::{Context, SharedString, Task};
use rex_client::{Block, BlockId, BlockStatus, SessionId};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// A program waits for an answer.
    Blocked,
    Working,
    Failed,
    Finished,
    /// A pane that was not on screen has written something since.
    Unseen,
}

/// A pane that needs a question before it closes.
#[derive(Clone, Debug, PartialEq)]
pub struct Concern {
    pub session: SessionId,
    pub block: BlockId,
    pub tile: Tile,
    pub text: SharedString,
}

/// The result of a program: since when it is there, and whether the user has seen it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Result {
    pub age: Duration,
    pub seen: bool,
}

/// `just_finished` is how long a result that was seen still counts.
fn reason(status: &BlockStatus, result: Option<Result>, just_finished: Duration) -> Option<Reason> {
    let is_news = result.is_some_and(|result| !result.seen || result.age < just_finished);
    // A status that the settings hide would be lost too.
    match badge(status, !is_news, Shown::ALL) {
        Some(Badge::Blocked) => Some(Reason::Blocked),
        _ if activity(status, Shown::ALL) != Activity::None => Some(Reason::Working),
        Some(Badge::Failed) => Some(Reason::Failed),
        Some(Badge::Done) => Some(Reason::Finished),
        Some(Badge::Unread) | None => None,
    }
}

impl Reason {
    fn sentence(self, name: &str) -> String {
        match self {
            Self::Blocked => format!("{name} is waiting for you"),
            Self::Working => format!("{name} is working"),
            Self::Failed => format!("{name} just failed"),
            Self::Finished => format!("{name} just finished"),
            Self::Unseen => format!("{name} has new output"),
        }
    }
}

impl Core {
    /// Why these panes should not close without a question. It knows at once, but not about
    /// unseen output.
    pub fn concerns(&self, blocks: &[BlockId], cx: &Context<Self>) -> Vec<Concern> {
        let just_finished = Settings::get(cx).just_finished_limit;
        let concern = |block: &BlockId| {
            let status = self.state.blocks.get(block)?;
            let reason = reason(status, self.marks.result(block), just_finished)?;
            self.concern(block, reason)
        };
        blocks.iter().filter_map(concern).collect()
    }

    /// The same for unseen output. A server that takes too long does not hold the user back.
    pub fn unseen(&self, blocks: &[BlockId], cx: &mut Context<Self>) -> Task<Vec<Concern>> {
        const PATIENCE: Duration = Duration::from_millis(300);
        let screens: Vec<_> = blocks
            .iter()
            .map(|block| (block.clone(), self.screen(block)))
            .collect();
        let timeout = cx.background_executor().timer(PATIENCE);
        cx.spawn(async move |core, cx| {
            let timeout = futures::FutureExt::shared(timeout);
            let mut concerns = Vec::new();
            for (block, screen) in screens {
                let answer = futures::future::select(Box::pin(screen), timeout.clone()).await;
                let futures::future::Either::Left((Some(screen), _)) = answer else {
                    continue;
                };
                let concern = core.read_with(cx, |core, _| {
                    let is_news = core.screens.is_news(&block, screen);
                    is_news.then(|| core.concern(&block, Reason::Unseen))?
                });
                concerns.extend(concern.ok().flatten());
            }
            concerns
        })
    }

    fn concern(&self, id: &BlockId, reason: Reason) -> Option<Concern> {
        let session = self.state.session_of(id)?;
        let block = session.block(id)?;
        let name = match reason {
            // As it is written on the tab.
            Reason::Unseen => match session.window_of(id) {
                Some(tab) if tab.blocks().count() == 1 => self.tab(tab).title.text,
                _ => self.block_title(block).text,
            },
            _ => self.program_name(block),
        };
        Some(Concern {
            session: session.id.clone(),
            block: id.clone(),
            tile: self.block_tile(block),
            text: reason.sentence(&name).into(),
        })
    }

    pub fn program_name(&self, block: &Block) -> SharedString {
        let status = self.state.blocks.get(&block.id);
        let name = status.and_then(|status| titles::program_name(status));
        name.map_or_else(|| self.block_title(block).text, Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::super::status::tests::says;
    use super::*;
    use rex_client::ProgramState;

    const LIMIT: Duration = Duration::from_secs(60);

    fn result(seconds: u64, seen: bool) -> Option<Result> {
        let age = Duration::from_secs(seconds);
        Some(Result { age, seen })
    }

    #[test]
    fn a_busy_program_needs_a_question() {
        let working = says(ProgramState::Working);
        assert_eq!(reason(&working, None, LIMIT), Some(Reason::Working));
        let blocked = says(ProgramState::Blocked);
        assert_eq!(reason(&blocked, None, LIMIT), Some(Reason::Blocked));
        let idle = says(ProgramState::Idle);
        assert_eq!(reason(&idle, None, LIMIT), None);
        assert_eq!(reason(&BlockStatus::default(), None, LIMIT), None);
    }

    #[test]
    fn a_result_counts_while_it_is_new_or_unseen() {
        let done = says(ProgramState::Done);
        let of = |result| reason(&done, result, LIMIT);
        assert_eq!(of(result(5, true)), Some(Reason::Finished));
        assert_eq!(of(result(500, false)), Some(Reason::Finished));
        assert_eq!(of(result(500, true)), None);
        let failed = says(ProgramState::Error);
        let unseen = reason(&failed, result(500, false), LIMIT);
        assert_eq!(unseen, Some(Reason::Failed));
    }
}
