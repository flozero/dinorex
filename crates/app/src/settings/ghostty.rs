//! Brings over what Ghostty has: the user sees what comes before anything changes.

use super::screen::{Question, Screen};
use dinorex_ui::controls::{SettingRow, button, setting_row};
use dinorex_ui::themes::{FromGhostty, has_ghostty_config, themes_folder};
use dinorex_ui::{Notice, NoticeKind, PillKind};
use gpui::{AppContext, Context, Window};
use std::cell::Cell;
use std::rc::Rc;

impl Screen {
    /// Only for who has Ghostty.
    pub(super) fn ghostty_row(&self, cx: &mut Context<Self>) -> Option<SettingRow> {
        let bring = button("ghostty", "Bring Over…", PillKind::Quiet)
            .on_click(cx.listener(|this, _, window, cx| this.read_ghostty(window, cx)));
        has_ghostty_config().then(|| {
            setting_row("Settings of Ghostty")
                .about("Its themes, its fonts and their size. Its files are only read.")
                .control(bring)
        })
    }

    pub fn read_ghostty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read = cx.background_spawn(async { FromGhostty::read() });
        cx.spawn_in(window, async move |this, cx| {
            let found = read.await;
            // It fails when the window has closed.
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(found) => this.ask_about_ghostty(found, window, cx),
                Err(problem) => this.tell_problem(problem, cx),
            });
        })
        .detach();
    }

    fn ask_about_ghostty(
        &mut self,
        found: FromGhostty,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if found.is_empty() {
            let why = found.problems.first().cloned();
            let nothing = "Ghostty has no theme, font or size of its own.".to_owned();
            return self.tell_problem(why.unwrap_or(nothing), cx);
        }
        let screen = cx.weak_entity();
        let (text, told) = (words(&found), brought(&found));
        let found = Cell::new(Some(found));
        let question = Question {
            title: "Bring These Over from Ghostty?".into(),
            text: text.into(),
            button: "Bring Over".into(),
            act: Rc::new(move |_, cx| {
                let (Some(found), Some(folder)) = (found.take(), themes_folder()) else {
                    return;
                };
                if let Err(problem) = found.apply(&folder, cx) {
                    // It fails when the window has closed.
                    let _ = screen.update(cx, |screen, cx| screen.tell_problem(problem, cx));
                    return;
                }
                let notice = Notice::new(NoticeKind::Done, "Brought Over from Ghostty");
                crate::shell::notify(notice.detail(told.clone()), cx);
            }),
        };
        self.ask(question, window, cx);
    }

    fn tell_problem(&mut self, problem: String, cx: &mut Context<Self>) {
        self.problem = Some(problem.into());
        cx.notify();
    }
}

/// `Nord, JetBrains Mono, 16 pt`.
fn brought(found: &FromGhostty) -> String {
    let mut names: Vec<_> = found.themes.iter().map(|it| it.name.to_string()).collect();
    names.extend(found.fonts.iter().cloned());
    names.extend(found.font_size.map(|size| format!("{size:.0} pt")));
    names.join(", ")
}

fn words(found: &FromGhostty) -> String {
    let problems = found.problems.join(" ");
    let text = format!(
        "{}. They take the place of what you chose here. {problems}",
        brought(found)
    );
    text.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_question_says_what_comes_and_what_does_not() {
        let found = FromGhostty {
            fonts: vec!["One Mono".into(), "Two".into()],
            font_size: Some(17.3),
            problems: vec!["The font \"X\" is not on this computer.".into()],
            ..FromGhostty::default()
        };
        assert_eq!(brought(&found), "One Mono, Two, 17 pt");
        assert!(words(&found).ends_with("The font \"X\" is not on this computer."));
    }
}
