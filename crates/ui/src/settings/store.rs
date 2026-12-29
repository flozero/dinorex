//! Keeps the settings and their file in step.
//!
//! ```json
//! {
//!   "interface.panes.density": "compact",
//!   "terminal.typography.size": 14
//! }
//! ```
//!
//! - The file only has what the user changed. A setting back to its default leaves the file.
//! - Edited by hand, it is read again and every window follows.
//! - Names that dinorex does not know stay in the file, and so do wrong values. A setting with a
//!   wrong value has its default, and [`settings_problem`] says why.
//! - A file that is not JSON is never written over. The settings stay as they were, and what the
//!   user changes meanwhile is written once the file is right again.
//! - A write that fails, as on a full disk, is tried again from time to time.
//!
//! What the command line asks for goes in with [`force_settings`]: it is above the file, never
//! written, and ends when the user changes the same setting.

use super::list::{self, Setting};
use super::{Settings, files};
use futures::StreamExt;
use gpui::{App, AppContext, Global, Task};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Several changes in a row, such as a slider that moves, are written once.
const WAIT: Duration = Duration::from_millis(150);

/// Before another try, when the file could not be written.
const RETRY: Duration = Duration::from_secs(5);

/// Names and values. `None` takes the name out of the file.
type Changes = BTreeMap<&'static str, Option<Value>>;

/// The global to observe for what is wrong in the file. See [`settings_problem`].
#[derive(Default)]
pub struct Store {
    /// `None`: nothing is kept.
    file: Option<PathBuf>,
    /// The last text of the file, to know our own changes.
    text: String,
    /// What was in the file the last time it was right.
    saved: Map<String, Value>,
    /// Not in the file yet.
    unsaved: Changes,
    forced: BTreeMap<&'static str, Value>,
    /// The settings before a preview.
    before: Option<Settings>,
    /// Why the file could not be read. It is not written meanwhile.
    failure: Option<String>,
    /// Why the last write did not work.
    unwritten: Option<String>,
    /// What is wrong with single settings, with their names.
    mistakes: Vec<(&'static str, String)>,
    writing: Option<Task<()>>,
    watching: Option<Task<()>>,
}

impl Global for Store {}

/// Reads the file, then follows it. Call it once, after `init`.
pub fn follow_settings_file(file: PathBuf, cx: &mut App) {
    let text = read(&file);
    let watched = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| files::watch(&files::folders_of(&file)));
    let watching = match watched {
        Ok(mut changes) => Some(cx.spawn({
            let file = file.clone();
            async move |cx| {
                while changes.next().await.is_some() {
                    let file = file.clone();
                    let text = cx.background_spawn(async move { read(&file) }).await;
                    cx.update(|cx| file_changed(text, cx));
                }
            }
        })),
        Err(error) => {
            log::warn!("{} is not watched: {error}", file.display());
            None
        }
    };
    let store = cx.global_mut::<Store>();
    store.file = Some(file);
    store.watching = watching;
    load(text, cx);
    cx.on_app_quit(|cx| {
        write_now(cx);
        async {}
    })
    .detach();
}

/// Changes the settings in every window, and keeps the change.
pub fn update_settings(cx: &mut App, change: impl Fn(&mut Settings)) {
    choose(&[], change, cx);
}

/// `chosen`: the settings that the user has named. A wrong value of theirs leaves the file, even
/// when the choice is the default that they had meanwhile.
fn choose(chosen: &[&'static Setting], change: impl Fn(&mut Settings), cx: &mut App) {
    let mut settings = Settings::get(cx).clone();
    change(&mut settings);
    let mut changes = differences(Settings::get(cx), &settings);
    let wrong = chosen.iter().filter(|setting| is_wrong(setting, cx));
    changes.extend(wrong.filter_map(|setting| Some((*setting, setting.value(&settings)?))));
    let store = cx.global_mut::<Store>();
    if let Some(before) = &mut store.before {
        change(before);
    }
    store.keep(changes);
    show(settings, cx);
    write_soon(cx);
}

/// The same with the name of the setting. The error is a sentence for the user.
pub fn change_setting(name: &str, value: Value, cx: &mut App) -> Result<(), String> {
    let setting = named(name)?;
    setting.set(&mut Settings::get(cx).clone(), &value)?;
    let change = |settings: &mut Settings| {
        // It has just worked.
        let _ = setting.set(settings, &value);
    };
    choose(&[setting], change, cx);
    Ok(())
}

/// Gives a setting its default value again.
pub fn reset_setting(name: &str, cx: &mut App) -> Result<(), String> {
    let default = named(name)?.default().unwrap_or_default();
    change_setting(name, default, cx)
}

/// Gives all these settings their default values again.
pub fn reset_settings(settings: impl Iterator<Item = &'static Setting>, cx: &mut App) {
    let settings: Vec<_> = settings.collect();
    let reset = |now: &mut Settings| {
        for setting in &settings {
            setting.reset(now);
        }
    };
    choose(&settings, reset, cx);
}

/// Whether there is something to reset: a value that is not the default, or a wrong one.
pub fn can_reset(setting: &Setting, cx: &App) -> bool {
    setting.is_changed(Settings::get(cx)) || is_wrong(setting, cx)
}

/// Whether the file has a wrong value for it.
fn is_wrong(setting: &Setting, cx: &App) -> bool {
    let mut mistakes = cx.global::<Store>().mistakes.iter();
    mistakes.any(|(name, _)| *name == setting.name)
}

/// Whether what the user has chosen for it is not known: the file, or its value there, is wrong.
/// To follow it, observe the global [`Store`].
pub fn is_setting_unsure(name: &str, cx: &App) -> bool {
    let store = cx.global::<Store>();
    store.failure.is_some() || store.mistakes.iter().any(|(wrong, _)| *wrong == name)
}

/// `settings.json`, when there is one to follow.
pub fn settings_file(cx: &App) -> Option<PathBuf> {
    cx.global::<Store>().file.clone()
}

/// Sets what the command line asks for, without keeping it.
pub fn force_settings(cx: &mut App, change: impl Fn(&mut Settings)) {
    let mut settings = Settings::get(cx).clone();
    change(&mut settings);
    let forced = differences(Settings::get(cx), &settings);
    let forced = forced
        .into_iter()
        .map(|(setting, value)| (setting.name, value));
    cx.global_mut::<Store>().forced.extend(forced);
    show(settings, cx);
}

/// Shows settings that the user has not chosen yet, such as a theme in a list. Each preview takes
/// the place of the one before. End it with [`keep_preview`] or [`cancel_preview`].
pub fn preview_settings(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let now = Settings::get(cx).clone();
    let before = cx.global_mut::<Store>().before.get_or_insert(now);
    let mut settings = before.clone();
    change(&mut settings);
    show(settings, cx);
}

/// Puts back the settings from before the preview, if there is one.
pub fn cancel_preview(cx: &mut App) {
    if let Some(before) = cx.global_mut::<Store>().before.take() {
        show(before, cx);
    }
}

/// The user takes what the preview shows.
pub fn keep_preview(cx: &mut App) {
    let shown = Settings::get(cx).clone();
    let store = cx.global_mut::<Store>();
    if let Some(before) = store.before.take() {
        store.keep(differences(&before, &shown));
        write_soon(cx);
    }
}

/// What is wrong in the file, in a sentence for the user. To follow it, observe the global
/// [`Store`].
pub fn settings_problem(cx: &App) -> Option<String> {
    let store = cx.global::<Store>();
    let failure = store.failure.as_ref().or(store.unwritten.as_ref());
    let mistakes: Vec<_> = store.mistakes.iter().map(|(_, it)| it.as_str()).collect();
    let mistakes = (!mistakes.is_empty()).then(|| mistakes.join(" "));
    failure.cloned().or(mistakes)
}

fn named(name: &str) -> Result<&'static Setting, String> {
    list::find(name).ok_or_else(|| format!("There is no setting \"{name}\"."))
}

/// The settings of the list that are not the same, with their new values.
fn differences(before: &Settings, after: &Settings) -> Vec<(&'static Setting, Value)> {
    let changed = |setting: &'static Setting| {
        let value = setting.value(after)?;
        (setting.value(before)? != value).then_some((setting, value))
    };
    list::settings().filter_map(changed).collect()
}

/// Gives new settings to every window.
fn show(settings: Settings, cx: &mut App) {
    let before = Settings::get(cx);
    if *before != settings {
        if before.window_transparency != settings.window_transparency {
            crate::show_behind_all(cx);
        }
        cx.set_least_frame_interval(settings.most_frames.interval());
        cx.set_global(settings);
        crate::refresh_theme(cx);
    }
}

impl Store {
    fn keep(&mut self, changes: Vec<(&'static Setting, Value)>) {
        for (setting, value) in changes {
            self.forced.remove(setting.name);
            self.mistakes.retain(|(name, _)| *name != setting.name);
            if self.file.is_some() {
                let is_default = setting.default().as_ref() == Some(&value);
                let kept = (!is_default).then_some(value);
                self.unsaved.insert(setting.name, kept);
            }
        }
    }

    /// The value of a setting from the file and from what is above it. `None`: its default.
    fn chosen(&self, name: &str) -> Option<&Value> {
        if let Some(value) = self.forced.get(name) {
            return Some(value);
        }
        match self.unsaved.get(name) {
            Some(changed) => changed.as_ref(),
            None => self.saved.get(name),
        }
    }

    /// Gives each setting of the list its chosen value. The other fields stay.
    fn apply(&mut self, settings: &mut Settings) {
        self.mistakes.clear();
        for setting in list::settings().filter(|setting| setting.is_ready()) {
            setting.reset(settings);
            if let Some(value) = self.chosen(setting.name).cloned()
                && let Err(mistake) = setting.set(settings, &value)
            {
                self.mistakes.push((setting.name, mistake));
            }
        }
    }
}

/// The text of the file, empty when there is none.
fn read(file: &Path) -> Result<String, String> {
    let text = files::read(file).map_err(|error| format!("settings.json cannot be read: {error}."));
    Ok(text?.unwrap_or_default())
}

fn file_changed(text: Result<String, String>, cx: &mut App) {
    let store = cx.global::<Store>();
    // A change of ours, or of another file of the folder.
    if store.failure.is_some() || text.as_ref() != Ok(&store.text) {
        load(text, cx);
    }
}

fn load(text: Result<String, String>, cx: &mut App) {
    let mut settings = Settings::get(cx).clone();
    let store = cx.global_mut::<Store>();
    match text.and_then(|text| Ok((parse(&text)?, text))) {
        Ok((saved, text)) => {
            store.saved = saved;
            store.text = text;
            store.failure = None;
            store.unwritten = None;
        }
        Err(failure) => {
            log::warn!("{failure}");
            store.failure = Some(failure);
            return;
        }
    }
    store.before = None;
    store.apply(&mut settings);
    for (_, mistake) in &store.mistakes {
        log::warn!("settings.json: {mistake}");
    }
    show(settings, cx);
    write_soon(cx);
}

fn parse(text: &str) -> Result<Map<String, Value>, String> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str(text) {
        Ok(Value::Object(saved)) => Ok(saved),
        Ok(_) => Err("settings.json has a mistake: it must start with {.".to_owned()),
        Err(error) => Err(format!("settings.json has a mistake: {error}.")),
    }
}

fn write_soon(cx: &mut App) {
    let store = cx.global::<Store>();
    if store.unsaved.is_empty() || store.file.is_none() || store.writing.is_some() {
        return;
    }
    let writing = cx.spawn(async move |cx| {
        cx.background_executor().timer(WAIT).await;
        while let Some((file, changes)) = cx.update(|cx| cx.global::<Store>().to_write()) {
            let written = cx.background_spawn({
                let changes = changes.clone();
                async move { write(&file, &changes) }
            });
            let written = written.await;
            let is_written = written.is_ok();
            cx.update(|cx| cx.global_mut::<Store>().written(changes, written));
            if !is_written {
                cx.background_executor().timer(RETRY).await;
            }
        }
        cx.update(|cx| cx.global_mut::<Store>().writing = None);
    });
    cx.global_mut::<Store>().writing = Some(writing);
}

/// Before the app stops.
fn write_now(cx: &mut App) {
    let store = cx.global_mut::<Store>();
    store.writing = None;
    if let Some((file, changes)) = store.to_write() {
        let written = write(&file, &changes);
        store.written(changes, written);
    }
}

impl Store {
    /// `None` when there is nothing to write, or when the file must be left alone.
    fn to_write(&self) -> Option<(PathBuf, Changes)> {
        let can_write = self.failure.is_none() && !self.unsaved.is_empty();
        can_write.then(|| Some((self.file.clone()?, self.unsaved.clone())))?
    }

    fn written(&mut self, changes: Changes, written: Result<Written, String>) {
        match written {
            Ok(written) => {
                // With an edit of the user in it, the file is still to be read as theirs.
                if written.before == self.text {
                    self.text = written.text;
                }
                self.saved = written.saved;
                self.unwritten = None;
                // The user may have changed one again meanwhile.
                self.unsaved
                    .retain(|name, value| changes.get(name) != Some(value));
            }
            Err(failure) => {
                log::warn!("{failure}");
                self.unwritten = Some(failure);
            }
        }
    }
}

struct Written {
    before: String,
    text: String,
    saved: Map<String, Value>,
}

/// Puts the changes in the file as it is now: the user can have edited it since.
fn write(file: &Path, changes: &Changes) -> Result<Written, String> {
    let before = read(file)?;
    let mut saved = parse(&before)?;
    for (name, value) in changes {
        match value {
            Some(value) => saved.insert((*name).to_owned(), value.clone()),
            None => saved.remove(*name),
        };
    }
    let mut text = serde_json::to_string_pretty(&saved).map_err(|error| error.to_string())?;
    text.push('\n');
    files::write_safely(file, &text)
        .map_err(|error| format!("settings.json cannot be written: {error}."))?;
    Ok(Written {
        before,
        text,
        saved,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::files::tests::test_folder;
    use crate::{ColorScheme, Density};
    use gpui::{TestAppContext, px};
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    struct Test<'a> {
        folder: PathBuf,
        file: PathBuf,
        cx: &'a mut TestAppContext,
    }

    impl<'a> Test<'a> {
        fn new(name: &str, text: Option<&str>, cx: &'a mut TestAppContext) -> Self {
            cx.executor().allow_parking();
            let folder = test_folder(name);
            let file = folder.join("settings.json");
            if let Some(text) = text {
                std::fs::write(&file, text).unwrap();
            }
            cx.update(|cx| {
                crate::init(Settings::default(), cx);
                follow_settings_file(file.clone(), cx);
            });
            Self { folder, file, cx }
        }

        fn get<T>(&mut self, read: impl FnOnce(&Settings) -> T) -> T {
            self.cx.update(|cx| read(Settings::get(cx)))
        }

        fn problem(&mut self) -> String {
            self.cx
                .update(|cx| settings_problem(cx))
                .unwrap_or_default()
        }

        fn saved(&self) -> Value {
            let text = std::fs::read_to_string(&self.file).unwrap_or_default();
            serde_json::from_str(&text).unwrap_or_default()
        }

        /// The changes of the file come from a thread.
        #[track_caller]
        fn wait(&mut self, mut done: impl FnMut(&mut Self) -> bool) {
            let start = Instant::now();
            while !done(self) {
                assert!(start.elapsed() < Duration::from_secs(5), "it never came");
                std::thread::sleep(Duration::from_millis(5));
                self.cx.executor().advance_clock(WAIT);
                self.cx.run_until_parked();
            }
        }
    }

    impl Drop for Test<'_> {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    #[gpui::test]
    fn the_file_only_has_what_was_changed(cx: &mut TestAppContext) {
        let text = r#"{"from.a.newer.dinorex": [1], "terminal.typography.size": 15}"#;
        let mut test = Test::new("changed", Some(text), cx);
        assert_eq!(test.get(|settings| settings.terminal_font_size), px(15.));
        test.cx.update(|cx| {
            update_settings(cx, |settings| settings.density = Density::Compact);
            update_settings(cx, |settings| settings.terminal_font_size = px(13.));
        });
        assert_eq!(test.get(|settings| settings.density), Density::Compact);
        let wanted = json!({"from.a.newer.dinorex": [1], "interface.panes.density": "compact"});
        test.wait(|test| test.saved() == wanted);
    }

    #[gpui::test]
    fn an_edited_file_is_followed(cx: &mut TestAppContext) {
        let mut test = Test::new("edited", None, cx);
        assert!(!test.file.exists());
        std::fs::write(&test.file, r#"{"interface.panes.density": "compact"}"#).unwrap();
        test.wait(|test| test.get(|settings| settings.density) == Density::Compact);
        // Without the file, everything is as it was at first.
        std::fs::remove_file(&test.file).unwrap();
        test.wait(|test| test.get(|settings| settings.density) == Density::Comfortable);
    }

    #[gpui::test]
    fn a_file_with_a_mistake_is_left_alone(cx: &mut TestAppContext) {
        let good = r#"{"interface.panes.density": "compact"}"#;
        let mut test = Test::new("mistake", Some(good), cx);
        let bad = r#"{"interface.panes.density": "comp"#;
        std::fs::write(&test.file, bad).unwrap();
        test.wait(|test| test.problem().contains("mistake"));
        assert_eq!(test.get(|settings| settings.density), Density::Compact);
        // A change works, but waits to be written.
        test.cx
            .update(|cx| change_setting("terminal.typography.size", json!(18), cx))
            .unwrap();
        assert_eq!(test.get(|settings| settings.terminal_font_size), px(18.));
        test.cx.executor().advance_clock(WAIT * 4);
        test.cx.run_until_parked();
        assert_eq!(std::fs::read_to_string(&test.file).unwrap(), bad);

        std::fs::write(&test.file, "{}").unwrap();
        test.wait(|test| test.saved() == json!({"terminal.typography.size": 18}));
        assert_eq!(test.get(|settings| settings.density), Density::Comfortable);
        assert_eq!(test.problem(), "");
    }

    #[gpui::test]
    fn a_wrong_value_has_its_default_and_stays_in_the_file(cx: &mut TestAppContext) {
        let text = r#"{"interface.panes.density": "huge", "terminal.typography.size": 20}"#;
        let mut test = Test::new("wrong", Some(text), cx);
        assert_eq!(test.get(|settings| settings.density), Density::Comfortable);
        assert_eq!(test.get(|settings| settings.terminal_font_size), px(20.));
        assert!(test.problem().contains("interface.panes.density"));
        test.cx
            .update(|cx| reset_setting("terminal.typography.size", cx))
            .unwrap();
        test.wait(|test| test.saved() == json!({"interface.panes.density": "huge"}));
    }

    #[gpui::test]
    fn the_command_line_is_above_the_file_until_the_user_chooses(cx: &mut TestAppContext) {
        let mut test = Test::new(
            "forced",
            Some(r#"{"interface.appearance.scheme": "dark"}"#),
            cx,
        );
        let scheme = |settings: &Settings| settings.color_scheme;
        test.cx.update(|cx| {
            force_settings(cx, |settings| settings.color_scheme = ColorScheme::Light);
            update_settings(cx, |settings| settings.density = Density::Compact);
        });
        test.wait(|test| test.saved()["interface.panes.density"] == "compact");
        assert_eq!(test.get(scheme), ColorScheme::Light);
        assert_eq!(test.saved()["interface.appearance.scheme"], "dark");
        test.cx.update(|cx| {
            update_settings(cx, |settings| settings.color_scheme = ColorScheme::Auto);
        });
        test.wait(|test| test.saved() == json!({"interface.panes.density": "compact"}));
        assert_eq!(test.get(scheme), ColorScheme::Auto);
    }

    #[gpui::test]
    fn a_preview_is_kept_or_not(cx: &mut TestAppContext) {
        let mut test = Test::new("preview", None, cx);
        let size = |settings: &Settings| settings.terminal_font_size;
        test.cx.update(|cx| {
            preview_settings(cx, |settings| settings.density = Density::Compact);
            preview_settings(cx, |settings| settings.terminal_font_size = px(30.));
        });
        assert_eq!(test.get(size), px(30.));
        // Each preview starts from the settings of the user.
        assert_eq!(test.get(|settings| settings.density), Density::Comfortable);
        // Another change meanwhile stays.
        test.cx.update(|cx| {
            update_settings(cx, |settings| settings.sidebar_width = px(300.));
            cancel_preview(cx);
        });
        assert_eq!(test.get(size), px(13.));
        assert_eq!(test.get(|settings| settings.sidebar_width), px(300.));
        assert_eq!(test.saved(), Value::Null);

        test.cx.update(|cx| {
            preview_settings(cx, |settings| settings.terminal_font_size = px(30.));
            keep_preview(cx);
        });
        test.wait(|test| test.saved() == json!({"terminal.typography.size": 30}));
        assert_eq!(test.get(size), px(30.));
    }

    #[gpui::test]
    fn what_was_just_changed_is_written_before_the_end(cx: &mut TestAppContext) {
        let mut test = Test::new("quit", None, cx);
        test.cx.update(|cx| {
            update_settings(cx, |settings| settings.density = Density::Compact);
            write_now(cx);
        });
        assert_eq!(test.saved(), json!({"interface.panes.density": "compact"}));
        assert_eq!(test.problem(), "");
    }

    #[gpui::test]
    fn a_file_that_cannot_be_written_is_tried_again(cx: &mut TestAppContext) {
        let mut test = Test::new("full", None, cx);
        // As with a full disk, the draft cannot be made.
        let allow = |folder: &Path, mode: u32| {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        allow(&test.folder, 0o500);
        test.cx
            .update(|cx| change_setting("terminal.typography.size", json!(18), cx))
            .unwrap();
        test.wait(|test| test.problem().contains("cannot be written"));
        // Something else in the folder does not hide the problem, nor starts a write at once.
        test.cx.update(|cx| {
            let text = cx.global::<Store>().text.clone();
            file_changed(Ok(text), cx);
        });
        assert!(test.problem().contains("cannot be written"));
        allow(&test.folder, 0o700);
        test.wait(|test| test.saved() == json!({"terminal.typography.size": 18}));
        test.wait(|test| test.problem().is_empty());
    }

    #[gpui::test]
    fn a_wrong_value_is_repaired_by_a_choice(cx: &mut TestAppContext) {
        let text = r#"{"interface.panes.density": "huge", "terminal.typography.size": "big"}"#;
        let mut test = Test::new("repaired", Some(text), cx);
        let mut change = |name: &str, value: Value| {
            test.cx
                .update(|cx| change_setting(name, value, cx).unwrap());
            test.problem()
        };
        let problem = change("terminal.typography.size", json!(20));
        assert!(!problem.contains("terminal.typography.size"), "{problem}");
        assert!(problem.contains("interface.panes.density"), "{problem}");
        // The default is what the wrong value has given until now.
        assert_eq!(change("interface.panes.density", json!("comfortable")), "");
        test.wait(|test| test.saved() == json!({"terminal.typography.size": 20}));
    }

    #[gpui::test]
    fn a_reset_takes_wrong_values_out_of_the_file(cx: &mut TestAppContext) {
        let text = r#"{"interface.panes.density": "huge", "from.a.newer.dinorex": 1}"#;
        let mut test = Test::new("reset", Some(text), cx);
        test.cx.update(|cx| reset_settings(list::settings(), cx));
        assert_eq!(test.problem(), "");
        test.wait(|test| test.saved() == json!({"from.a.newer.dinorex": 1}));
    }
}
