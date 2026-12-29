//! What the status of a pane means for the user.

use crate::untrusted::clean;
use dinorex_ui::Settings;
use gpui::SharedString;
use rex_client::{BlockStatus, Program, ProgramState};
use serde::{Deserialize, Serialize};
use std::time::SystemTime;

/// The longest message that is kept.
const MESSAGE: usize = 400;

/// Of several panes, the greatest one matters most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    Idle,
    Done,
    Working,
    Failed,
    /// It waits for the user.
    Blocked,
}

impl Kind {
    fn of(state: ProgramState) -> Self {
        match state {
            ProgramState::Idle => Self::Idle,
            ProgramState::Done => Self::Done,
            ProgramState::Working => Self::Working,
            ProgramState::Error => Self::Failed,
            ProgramState::Blocked => Self::Blocked,
        }
    }

    /// It stays until the program does something else.
    pub fn is_result(self) -> bool {
        matches!(self, Self::Done | Self::Failed)
    }
}

/// The statuses that the settings let show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    /// On the tabs, and in Activity.
    pub tabs: bool,
    pub working: bool,
    pub blocked: bool,
    pub failed: bool,
    pub done: bool,
}

impl Shown {
    pub const ALL: Self = Self {
        tabs: true,
        working: true,
        blocked: true,
        failed: true,
        done: true,
    };

    pub fn new(settings: &Settings) -> Self {
        Self {
            tabs: settings.tab_activity,
            working: settings.when_working.shown,
            blocked: settings.when_blocked.shown,
            failed: settings.when_failed.shown,
            done: settings.when_done.shown,
        }
    }

    fn has(self, kind: Kind) -> bool {
        match kind {
            Kind::Idle => true,
            Kind::Done => self.done,
            Kind::Working => self.working,
            Kind::Failed => self.failed,
            Kind::Blocked => self.blocked,
        }
    }
}

/// What a pane says now.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub kind: Kind,
    /// Of a program that works or waits, from 0 to 100.
    pub progress: Option<u8>,
    /// What a blocked program waits for: `permission`, `question` or `auth`.
    waits_for: Option<String>,
    pub message: Option<SharedString>,
    pub since: Option<SystemTime>,
}

impl Report {
    fn new(program: &Program) -> Self {
        let text = program.msg.as_deref().or(program.title.as_deref());
        let text = text.map(|text| clean(text, MESSAGE));
        Self {
            kind: Kind::of(program.state),
            progress: program.progress.map(|progress| progress.min(100)),
            waits_for: program.kind.clone(),
            message: text.filter(|text| !text.is_empty()).map(Into::into),
            since: program.updated_at,
        }
    }

    /// Over the message of a program that needs the user.
    pub fn reason(&self) -> Option<&'static str> {
        match (self.kind, self.waits_for.as_deref()) {
            (Kind::Failed, _) => Some("Failed"),
            (Kind::Blocked, Some("permission")) => Some("Waiting for permission"),
            (Kind::Blocked, Some("question")) => Some("Waiting for an answer"),
            (Kind::Blocked, Some("auth")) => Some("Waiting for a password"),
            (Kind::Blocked, _) => Some("Waiting for you"),
            _ => None,
        }
    }
}

/// The program of the pane speaks for the ones it started, unless it says nothing itself.
fn main_program(status: &BlockStatus) -> Option<&Program> {
    let root = status.programs.first().filter(|first| first.id.is_empty());
    root.or_else(|| {
        let programs = status.programs.iter();
        programs.max_by_key(|program| Kind::of(program.state))
    })
}

/// What the program of the pane says, or its progress bar.
pub fn report(status: &BlockStatus, shown: Shown) -> Option<Report> {
    let said = main_program(status).map(Report::new);
    let working = || {
        let bar = status.progress.as_ref();
        let bar = bar.filter(|bar| matches!(bar.state.as_str(), "set" | "indeterminate"))?;
        Some(Report {
            kind: Kind::Working,
            progress: bar.progress.filter(|_| bar.state == "set"),
            waits_for: None,
            message: None,
            since: None,
        })
    };
    let report = said.or_else(working);
    report.filter(|report| shown.has(report.kind))
}

/// Everything that programs say in the pane, with the main one first.
pub fn all_reports(status: &BlockStatus, shown: Shown) -> Vec<(Option<SharedString>, Report)> {
    let mut reports: Vec<_> = report(status, shown)
        .into_iter()
        .map(|r| (None, r))
        .collect();
    let children = status
        .programs
        .iter()
        .filter(|program| !program.id.is_empty());
    for program in children {
        let name = program.title.as_deref().unwrap_or(&program.id);
        let report = Report::new(program);
        if shown.has(report.kind) {
            reports.push((Some(clean(name, MESSAGE).into()), report));
        }
    }
    reports
}

/// What the dot on the icon says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Badge {
    /// The user marked it, or a bell rang.
    Unread,
    Done,
    Failed,
    /// A program waits for the user.
    Blocked,
}

/// `seen`: the user has already looked at the result.
pub fn badge(status: &BlockStatus, seen: bool, shown: Shown) -> Option<Badge> {
    // A program can wait behind another one that works.
    let blocked = |program: &Program| program.state == ProgramState::Blocked;
    if shown.blocked && status.programs.iter().any(blocked) {
        return Some(Badge::Blocked);
    }
    match report(status, shown)?.kind {
        Kind::Failed if !seen => Some(Badge::Failed),
        Kind::Done if !seen => Some(Badge::Done),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    None,
    Working,
    /// From 0 to 100.
    Progress(u8),
}

/// Whether something works in the pane, be it behind another program.
pub fn activity(status: &BlockStatus, shown: Shown) -> Activity {
    if !shown.working {
        return Activity::None;
    }
    let working = |program: &&Program| program.state == ProgramState::Working;
    let program = status.programs.iter().find(working).map(Report::new);
    let bar = || report(status, shown).filter(|report| report.kind == Kind::Working);
    match program.or_else(bar) {
        Some(Report {
            progress: Some(progress),
            ..
        }) => Activity::Progress(progress),
        Some(_) => Activity::Working,
        None => Activity::None,
    }
}

/// What the program that needs the user asks or tells.
pub fn message(status: &BlockStatus, shown: Shown) -> Option<SharedString> {
    let blocked = |program: &&Program| program.state == ProgramState::Blocked;
    match status.programs.iter().find(blocked) {
        Some(program) if shown.blocked => Report::new(program).message,
        _ => report(status, shown)?.message,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use rex_client::Progress;

    pub fn program(id: &str, state: ProgramState) -> Program {
        Program {
            id: id.to_owned(),
            state,
            kind: None,
            progress: None,
            app: None,
            effective_app: None,
            title: None,
            msg: None,
            updated_at: None,
        }
    }

    pub fn status(programs: Vec<Program>) -> BlockStatus {
        BlockStatus {
            programs,
            ..Default::default()
        }
    }

    pub fn says(state: ProgramState) -> BlockStatus {
        status(vec![program("", state)])
    }

    pub fn report_of(status: &BlockStatus) -> Option<Report> {
        report(status, Shown::ALL)
    }

    #[test]
    fn results_are_news_until_seen() {
        let done = says(ProgramState::Done);
        assert_eq!(badge(&done, false, Shown::ALL), Some(Badge::Done));
        assert_eq!(badge(&done, true, Shown::ALL), None);
    }

    #[test]
    fn a_question_stays_until_it_is_answered() {
        let mut blocked = says(ProgramState::Blocked);
        blocked.programs[0].msg = Some("Apply\nchanges?".into());
        assert_eq!(badge(&blocked, true, Shown::ALL), Some(Badge::Blocked));
        assert_eq!(message(&blocked, Shown::ALL).unwrap(), "Apply changes?");
    }

    #[test]
    fn progress_comes_from_the_program_or_the_terminal() {
        let mut working = says(ProgramState::Working);
        working.programs[0].progress = Some(40);
        assert_eq!(activity(&working, Shown::ALL), Activity::Progress(40));
        let bar = |state: &str| BlockStatus {
            progress: Some(Progress {
                state: state.into(),
                progress: None,
            }),
            ..Default::default()
        };
        assert_eq!(
            activity(&bar("indeterminate"), Shown::ALL),
            Activity::Working
        );
        assert_eq!(activity(&bar("pause"), Shown::ALL), Activity::None);
    }

    #[test]
    fn the_main_program_speaks_for_its_helpers() {
        let helpers = [ProgramState::Done, ProgramState::Working].map(|state| program("a", state));
        let mut programs = vec![program("", ProgramState::Working)];
        programs.extend(helpers);
        let busy = status(programs);
        assert_eq!(
            badge(&busy, false, Shown::ALL),
            None,
            "only a helper is done"
        );
        assert_eq!(report(&busy, Shown::ALL).unwrap().kind, Kind::Working);
        assert_eq!(all_reports(&busy, Shown::ALL).len(), 3);

        let asks = status(vec![
            program("", ProgramState::Working),
            program("a", ProgramState::Blocked),
        ]);
        assert_eq!(badge(&asks, false, Shown::ALL), Some(Badge::Blocked));
        let alone = status(vec![
            program("a", ProgramState::Done),
            program("b", ProgramState::Error),
        ]);
        assert_eq!(report(&alone, Shown::ALL).unwrap().kind, Kind::Failed);
    }

    #[test]
    fn a_status_can_be_turned_off() {
        let no_done = Shown {
            done: false,
            ..Shown::ALL
        };
        let done = says(ProgramState::Done);
        assert_eq!(badge(&done, false, no_done), None);
        assert_eq!(report(&done, no_done), None);
        let no_dots = Shown {
            working: false,
            ..Shown::ALL
        };
        assert_eq!(
            activity(&says(ProgramState::Working), no_dots),
            Activity::None
        );
    }
}
