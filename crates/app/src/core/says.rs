//! What a pane says of its program in a list, in a word or two: `Done 19h`.

use super::Core;
use super::tab::{Activity, Badge, activity, badge};
use gpui::SharedString;
use rex_client::BlockId;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Done,
    Failed,
    Working,
    Waiting,
}

/// Of several panes, the greatest one matters most.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Says {
    rank: Rank,
    pub text: SharedString,
}

impl Core {
    pub fn says(&self, block: &BlockId) -> Option<Says> {
        let status = self.state.blocks.get(block)?;
        let age = self.results.get(block).map(|result| result.age);
        let ended = |word: &str| match age.and_then(short_age) {
            Some(age) => format!("{word} {age}"),
            None => word.to_owned(),
        };
        let (rank, text) = match (badge(status, false), activity(status)) {
            (Some(Badge::Blocked), _) => (Rank::Waiting, "Waiting for You".to_owned()),
            (_, Activity::Working) => (Rank::Working, "Working".to_owned()),
            (_, Activity::Progress(done)) => (Rank::Working, format!("Working {done}%")),
            (Some(Badge::Error), _) => (Rank::Failed, ended("Failed")),
            (Some(Badge::Done), _) => (Rank::Done, ended("Done")),
            (None, Activity::None) => return None,
        };
        Some(Says {
            rank,
            text: text.into(),
        })
    }
}

/// `None` for less than a minute.
fn short_age(age: Duration) -> Option<String> {
    let minutes = age.as_secs() / 60;
    match minutes {
        0 => None,
        1..60 => Some(format!("{minutes}m")),
        60..1440 => Some(format!("{}h", minutes / 60)),
        _ => Some(format!("{}d", minutes / 1440)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_are_short() {
        let age = |minutes: u64| short_age(Duration::from_secs(minutes * 60));
        assert_eq!(age(0), None);
        assert_eq!(age(59).as_deref(), Some("59m"));
        assert_eq!(age(19 * 60 + 5).as_deref(), Some("19h"));
        assert_eq!(age(50 * 60).as_deref(), Some("2d"));
    }
}
