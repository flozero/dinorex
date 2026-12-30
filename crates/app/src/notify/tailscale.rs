//! Tells when the Tailscale of the server of this computer needs the user: its sign-in is lost, an
//! administrator has to approve the device, or it does not work.

use super::{About, Notifier, Topic, desktop, windows};
use crate::core::Core;
use crate::failure;
use dinorex_ui::Settings;
use dinorex_ui::settings::list::Page;
use gpui::{App, Context, Entity, Subscription};
use rex_client::Update;
use serde::Deserialize;
use serde_json::json;

/// What the server says of it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Status {
    /// `disabled`, `starting`, `needs_login`, `needs_machine_approval` or `running`.
    state: String,
    error: Option<String>,
}

#[derive(Deserialize)]
struct Answer {
    /// `None` when the server has no Tailscale.
    tailscale: Option<Status>,
}

#[derive(Clone, Debug, PartialEq)]
enum Trouble {
    SignIn,
    Approval,
    Failure(String),
}

#[derive(Debug, PartialEq)]
enum Change {
    Nothing,
    Tell(Trouble),
    Over,
}

#[derive(Default)]
pub struct Watch {
    /// The first status is only noted: the user finds what was wrong before in the settings.
    is_known: bool,
    was_signed_in: bool,
    trouble: Option<Trouble>,
    _updates: Option<Subscription>,
}

impl Watch {
    fn take(&mut self, status: &Status) -> Change {
        match (status.state.as_str(), &status.error) {
            ("running", _) => self.was_signed_in = true,
            // The user has turned it off, or has signed out.
            ("disabled", None) => self.was_signed_in = false,
            _ => {}
        }
        let trouble = match (status.state.as_str(), &status.error) {
            // It tries again: whether the trouble is over comes next.
            ("starting", None) => self.trouble.clone(),
            // Else the user is signing in now.
            ("needs_login", _) if self.was_signed_in => Some(Trouble::SignIn),
            ("needs_machine_approval", _) => Some(Trouble::Approval),
            (_, Some(why)) => Some(Trouble::Failure(why.clone())),
            _ => None,
        };
        let before = std::mem::replace(&mut self.trouble, trouble.clone());
        let is_first = !std::mem::replace(&mut self.is_known, true);
        match trouble {
            _ if is_first || trouble == before => Change::Nothing,
            Some(trouble) => Change::Tell(trouble),
            None => Change::Over,
        }
    }
}

impl Trouble {
    fn is_wanted(&self, settings: &Settings) -> bool {
        match self {
            Self::SignIn => settings.tells_tailscale_sign_in,
            Self::Approval => settings.tells_tailscale_approval,
            Self::Failure(_) => settings.tells_tailscale_failures,
        }
    }

    fn texts(&self) -> (String, String) {
        let (title, body) = match self {
            Self::SignIn => (
                "Tailscale Needs You to Sign In",
                "Your other devices cannot reach this computer until then.".into(),
            ),
            Self::Approval => (
                "Tailscale Waits for an Approval",
                "An administrator of the tailnet has to approve this computer.".into(),
            ),
            Self::Failure(why) => ("Tailscale Does Not Work", failure::sentence(why)),
        };
        (title.into(), body)
    }
}

impl Notifier {
    /// `core`: the server of this computer.
    pub(super) fn follow_tailscale(&mut self, core: &Entity<Core>, cx: &mut Context<Self>) {
        let updates = cx.subscribe(core, |this, core, update: &Update, cx| {
            if *update == Update::TailscaleChanged {
                this.ask_tailscale(&core, cx);
            }
        });
        self.tailscale._updates = Some(updates);
        self.ask_tailscale(core, cx);
    }

    fn ask_tailscale(&mut self, core: &Entity<Core>, cx: &mut Context<Self>) {
        let reply = core.read(cx).rex().call("server.status", json!({}));
        cx.spawn(async move |this, cx| {
            // Without a connection, the next one asks again.
            let answer = reply.await.ok();
            let answer = answer.and_then(|answer| serde_json::from_value::<Answer>(answer).ok());
            let Some(status) = answer.and_then(|answer| answer.tailscale) else {
                return;
            };
            // It fails only when the app is closing.
            let _ = this.update(cx, |this, cx| this.hear_tailscale(&status, cx));
        })
        .detach();
    }

    fn hear_tailscale(&mut self, status: &Status, cx: &mut Context<Self>) {
        self.drop_closed_notices(cx);
        match self.tailscale.take(status) {
            Change::Nothing => {}
            Change::Tell(trouble) if trouble.is_wanted(Settings::get(cx)) && !is_on_page(cx) => {
                let on_desktop = windows::front(cx).is_none();
                let texts = trouble.texts();
                self.put(Topic::Tailscale, About::Tailscale, texts, on_desktop, cx);
            }
            Change::Tell(_) | Change::Over => self.withdraw(&desktop::Topic::Tailscale, cx),
        }
    }
}

/// The user sees it in the settings.
fn is_on_page(cx: &App) -> bool {
    let front = windows::front(cx);
    let settings = front.and_then(|front| front.read(cx).settings().cloned());
    settings.is_some_and(|settings| settings.read(cx).page() == Page::Server)
}

#[cfg(test)]
pub fn is_known(cx: &App) -> bool {
    let notifier = &cx.global::<super::Shared>().0;
    notifier.read(cx).tailscale.is_known
}

/// As if the server had said it: the ones of the tests have no Tailscale.
#[cfg(test)]
pub fn says(state: &str, error: Option<&str>, cx: &mut App) {
    let status = Status {
        state: state.into(),
        error: error.map(Into::into),
    };
    let notifier = cx.global::<super::Shared>().0.clone();
    notifier.update(cx, |this, cx| this.hear_tailscale(&status, cx));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: &str, error: Option<&str>) -> Status {
        Status {
            state: state.into(),
            error: error.map(Into::into),
        }
    }

    fn take(watch: &mut Watch, state: &str) -> Change {
        watch.take(&status(state, None))
    }

    #[test]
    fn a_lost_sign_in_is_told_and_not_a_first_one() {
        let mut watch = Watch::default();
        for state in ["disabled", "starting", "needs_login", "starting", "running"] {
            assert_eq!(take(&mut watch, state), Change::Nothing, "{state}");
        }
        assert_eq!(take(&mut watch, "starting"), Change::Nothing);
        let told = Change::Tell(Trouble::SignIn);
        assert_eq!(take(&mut watch, "needs_login"), told);
        assert_eq!(take(&mut watch, "needs_login"), Change::Nothing);
        assert_eq!(take(&mut watch, "running"), Change::Over);

        // Signing out, then in again.
        take(&mut watch, "disabled");
        assert_eq!(take(&mut watch, "needs_login"), Change::Nothing);
    }

    #[test]
    fn what_was_wrong_at_the_start_is_not_news() {
        let mut watch = Watch::default();
        assert_eq!(take(&mut watch, "needs_machine_approval"), Change::Nothing);
        assert_eq!(take(&mut watch, "running"), Change::Over);
        let told = Change::Tell(Trouble::Approval);
        assert_eq!(take(&mut watch, "needs_machine_approval"), told);
    }

    #[test]
    fn a_failure_is_told_with_its_reason() {
        let mut watch = Watch::default();
        take(&mut watch, "running");
        let why = |why: &str| Change::Tell(Trouble::Failure(why.into()));
        assert_eq!(
            watch.take(&status("disabled", Some("no way"))),
            why("no way")
        );
        assert_eq!(watch.take(&status("starting", Some("other"))), why("other"));
        assert_eq!(take(&mut watch, "disabled"), Change::Over);
    }

    #[test]
    fn a_failure_that_tries_again_is_told_once() {
        let mut watch = Watch::default();
        take(&mut watch, "running");
        let failed = status("disabled", Some("no way"));
        assert!(matches!(watch.take(&failed), Change::Tell(_)));
        for _ in 0..3 {
            assert_eq!(take(&mut watch, "starting"), Change::Nothing);
            assert_eq!(watch.take(&failed), Change::Nothing);
        }
        take(&mut watch, "starting");
        assert_eq!(take(&mut watch, "running"), Change::Over);
        assert!(matches!(watch.take(&failed), Change::Tell(_)));
    }
}
