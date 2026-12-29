//! What to do with what a program tells. Only decisions here.

use crate::core::{Kind, Report, What};
use dinorex_ui::{Settings, Sound, StatusAlerts};
use gpui::SharedString;
use std::time::{Duration, Instant};

/// Where the user is, when the news comes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scene {
    /// A window of the app is the active one.
    pub in_front: bool,
    /// The pane is on screen in it.
    pub watched: bool,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Nothing,
    InApp,
    Desktop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reaction {
    pub show: Show,
    pub sound: Sound,
}

const NOTHING: Reaction = Reaction {
    show: Show::Nothing,
    sound: Sound::None,
};

pub fn alerts(kind: Kind, settings: &Settings) -> StatusAlerts {
    match kind {
        Kind::Working => settings.when_working,
        Kind::Blocked => settings.when_blocked,
        Kind::Failed => settings.when_failed,
        Kind::Done => settings.when_done,
        Kind::Idle => StatusAlerts {
            shown: true,
            notifies: false,
            sound: Sound::None,
        },
    }
}

pub fn react(what: &What, scene: Scene, settings: &Settings) -> Reaction {
    // The user already sees the pane, or does not want to hear of it.
    if scene.watched || scene.muted {
        return NOTHING;
    }
    let show = |wanted: bool, on_desktop: bool| match (wanted, scene.in_front) {
        (true, true) => Show::InApp,
        (true, false) if on_desktop => Show::Desktop,
        _ => Show::Nothing,
    };
    match what {
        What::Status(report) => {
            let alerts = alerts(report.kind, settings);
            Reaction {
                show: show(alerts.notifies, settings.system_notifications),
                sound: match settings.sounds {
                    true => alerts.sound,
                    false => Sound::None,
                },
            }
        }
        What::Notification { .. } => Reaction {
            show: show(settings.program_notifications, true),
            sound: Sound::None,
        },
        What::Message(_) | What::Bell => NOTHING,
    }
}

/// The first line of the notification of a status.
pub fn sentence(name: &str, report: &Report) -> String {
    match report.kind {
        Kind::Blocked => match report.reason() {
            Some("Waiting for permission") => format!("{name} needs a permission"),
            Some("Waiting for an answer") => format!("{name} has a question"),
            Some("Waiting for a password") => format!("{name} needs a password"),
            _ => format!("{name} is waiting for you"),
        },
        Kind::Failed => format!("{name} has failed"),
        Kind::Done => format!("{name} is done"),
        Kind::Working | Kind::Idle => format!("{name} is working"),
    }
}

/// Counts the panes with a new notification, to put the ones of a crowd together.
#[derive(Default)]
pub struct Crowd(Vec<(Instant, SharedString)>);

impl Crowd {
    /// More than this many in this time are one notification.
    const MOST: usize = 3;
    const TIME: Duration = Duration::from_secs(5);

    /// Whether the one of this pane, by its [`crate::core::Core::unique`], is part of a crowd.
    pub fn joins(&mut self, pane: &SharedString, now: Instant) -> bool {
        self.0
            .retain(|(at, other)| now.duration_since(*at) < Self::TIME && other != pane);
        self.0.push((now, pane.clone()));
        self.0.len() > Self::MOST
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::status_tests::says;
    use rex_client::ProgramState;

    const AWAY: Scene = Scene {
        in_front: false,
        watched: false,
        muted: false,
    };

    fn status(state: ProgramState) -> What {
        What::Status(crate::core::status_tests::report_of(&says(state)).unwrap())
    }

    fn asked() -> What {
        What::Notification {
            title: String::new(),
            body: "ready".into(),
        }
    }

    #[test]
    fn the_desktop_is_for_when_the_app_is_behind() {
        let settings = Settings::default();
        let front = Scene {
            in_front: true,
            ..AWAY
        };
        for what in [status(ProgramState::Blocked), asked()] {
            assert_eq!(react(&what, AWAY, &settings).show, Show::Desktop);
            assert_eq!(react(&what, front, &settings).show, Show::InApp);
        }
        assert_eq!(
            react(&status(ProgramState::Working), AWAY, &settings),
            NOTHING
        );
        assert_eq!(react(&What::Bell, AWAY, &settings), NOTHING);
    }

    #[test]
    fn a_pane_on_screen_or_muted_says_nothing() {
        let settings = Settings::default();
        let watched = Scene {
            in_front: true,
            watched: true,
            ..AWAY
        };
        let muted = Scene {
            muted: true,
            ..AWAY
        };
        for scene in [watched, muted] {
            assert_eq!(
                react(&status(ProgramState::Done), scene, &settings),
                NOTHING
            );
            assert_eq!(react(&asked(), scene, &settings), NOTHING);
        }
    }

    #[test]
    fn each_part_can_be_turned_off() {
        let done = status(ProgramState::Done);
        let silent = Settings {
            sounds: false,
            ..Settings::default()
        };
        let reaction = react(&done, AWAY, &silent);
        assert_eq!(
            reaction,
            Reaction {
                show: Show::Desktop,
                ..NOTHING
            }
        );
        let mut settings = Settings {
            system_notifications: false,
            program_notifications: false,
            ..Settings::default()
        };
        let reaction = react(&done, AWAY, &settings);
        assert_eq!(
            reaction,
            Reaction {
                sound: Sound::Success,
                ..NOTHING
            }
        );
        assert_eq!(react(&asked(), AWAY, &settings), NOTHING);
        settings.when_done.sound = Sound::None;
        assert_eq!(react(&done, AWAY, &settings), NOTHING);
    }

    #[test]
    fn many_at_once_are_one() {
        let start = Instant::now();
        let mut crowd = Crowd::default();
        let panes = ["a", "a", "b", "a", "c", "d", "e"].map(SharedString::from);
        let joins: Vec<_> = panes.iter().map(|pane| crowd.joins(pane, start)).collect();
        assert_eq!(joins, [false, false, false, false, false, true, true]);
        assert!(!crowd.joins(&panes[0], start + Crowd::TIME));
    }
}
