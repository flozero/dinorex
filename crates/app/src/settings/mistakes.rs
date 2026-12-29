//! Tells the user what is wrong in `settings.json` and in their themes, with the file to open.
//! `keymap` does it for the shortcuts.

use super::files::open_file;
use dinorex_ui::{Notice, NoticeKind, Store, Themes, settings_file, settings_problem};
use gpui::{App, Global};
use std::path::PathBuf;

/// What was told last, to tell each mistake once.
#[derive(Default)]
struct Told {
    settings: Option<String>,
    theme: Option<String>,
}

impl Global for Told {}

pub fn follow(cx: &mut App) {
    cx.set_global(Told::default());
    cx.observe_global::<Store>(tell_settings).detach();
    cx.observe_global::<Themes>(tell_themes).detach();
    tell_settings(cx);
    tell_themes(cx);
}

fn tell_settings(cx: &mut App) {
    let problem = settings_problem(cx);
    let told = &mut cx.global_mut::<Told>().settings;
    if *told != problem {
        *told = problem.clone();
        let file = settings_file(cx);
        tell("settings-mistake", "Mistake in Settings", problem, file, cx);
    }
}

fn tell_themes(cx: &mut App) {
    let mistake = Themes::get(cx).mistakes().first().cloned();
    let (problem, file) = mistake.map(|it| (it.text, it.file)).unzip();
    let told = &mut cx.global_mut::<Told>().theme;
    if *told != problem {
        *told = problem.clone();
        tell("theme-mistake", "Mistake in a Theme", problem, file, cx);
    }
}

/// `None`: it is repaired.
fn tell(
    topic: &'static str,
    title: &'static str,
    problem: Option<String>,
    file: Option<PathBuf>,
    cx: &mut App,
) {
    let Some(problem) = problem else {
        return crate::shell::dismiss(topic, cx);
    };
    let notice = Notice::new(NoticeKind::Error, title)
        .detail(problem)
        .about(topic);
    let notice = match file {
        Some(file) => notice.button("Open File", move |_, cx| open_file(&file, cx)),
        None => notice,
    };
    crate::shell::notify(notice, cx);
}
