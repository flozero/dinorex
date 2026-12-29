//! What a pane says of its program in a list, in a word or two: `Done 19h`.

use super::Core;
use super::status::{Kind, Report, all_reports, report};
use gpui::SharedString;
use rex_client::BlockId;
use std::time::Duration;

/// Of several panes, the greatest one matters most.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Says {
    kind: Kind,
    pub text: SharedString,
}

impl Core {
    pub fn report(&self, block: &BlockId) -> Option<Report> {
        report(self.state.blocks.get(block)?, self.shown)
    }

    /// Everything that programs say in a pane, the main one first.
    pub fn all_reports(&self, block: &BlockId) -> Vec<(Option<SharedString>, Report)> {
        let status = self.state.blocks.get(block);
        status.map_or_else(Vec::new, |status| all_reports(status, self.shown))
    }

    pub fn says(&self, block: &BlockId) -> Option<Says> {
        let report = self.report(block)?;
        let text = self.sentence(block, &report)?;
        Some(Says {
            kind: report.kind,
            text: text.into(),
        })
    }

    /// `None` for a program that does nothing.
    pub fn sentence(&self, block: &BlockId, report: &Report) -> Option<String> {
        let ended = |word: &str| match self.age(block) {
            Some(age) => format!("{word} {age}"),
            None => word.to_owned(),
        };
        Some(match (report.kind, report.progress) {
            (Kind::Blocked, _) => "Waiting for You".to_owned(),
            (Kind::Working, Some(done)) => format!("Working {done}%"),
            (Kind::Working, None) => "Working".to_owned(),
            (Kind::Failed, _) => ended("Failed"),
            (Kind::Done, _) => ended("Done"),
            (Kind::Idle, _) => return None,
        })
    }

    /// Since when the result of a pane is there: `19h`.
    pub fn age(&self, block: &BlockId) -> Option<String> {
        short_age(self.marks.result(block)?.age)
    }
}

/// `None` for less than a minute.
pub fn short_age(age: Duration) -> Option<String> {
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
