//! The paths inserted last, for the next time. Every session has the same ones.

use crate::windows;
use dinorex_ui::Settings;
use gpui::{App, Global};

const MOST: usize = 20;

#[derive(Default)]
pub struct RecentPaths(Vec<String>);

impl Global for RecentPaths {}

/// The ones of the last run.
pub fn init(paths: Vec<String>, cx: &mut App) {
    cx.set_global(RecentPaths(paths));
}

/// The last one is the first.
pub fn get(cx: &App) -> &[String] {
    let recent = cx.try_global::<RecentPaths>();
    match Settings::get(cx).recent_paths {
        true => recent.map_or(&[], |recent| &recent.0),
        false => &[],
    }
}

pub fn add(path: String, cx: &mut App) {
    if !Settings::get(cx).recent_paths || path.is_empty() {
        return;
    }
    change(cx, |paths| {
        paths.retain(|other| *other != path);
        paths.insert(0, path);
        paths.truncate(MOST);
    });
}

pub fn forget(path: &str, cx: &mut App) {
    change(cx, |paths| paths.retain(|other| other != path));
}

fn change(cx: &mut App, change: impl FnOnce(&mut Vec<String>)) {
    change(&mut cx.default_global::<RecentPaths>().0);
    windows::save(cx);
}
