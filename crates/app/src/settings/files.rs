//! The files of the user that the settings open and import, and the text for a report.

use super::controls::theme_setting;
use super::screen::Screen;
use crate::hosts;
use crate::keymap;
use dinorex_ui::settings::list;
use dinorex_ui::themes;
use dinorex_ui::{Notice, NoticeKind, Settings, change_setting};
use gpui::{App, AppContext, ClipboardItem, Context, PathPromptOptions, Task, Window};
use std::fmt::Write;
use std::path::{Path, PathBuf};

/// Opens a file or a folder with the app of the system.
pub fn open_file(file: &Path, cx: &mut App) {
    if file.exists() {
        return cx.open_with_system(file);
    }
    let detail = format!("{} does not exist.", short(file));
    let notice = Notice::new(NoticeKind::Info, "No File Yet").detail(detail);
    crate::shell::notify(notice, cx);
}

/// The same for `settings.json`. It is made first: the user wants to write in it.
pub fn open_settings_file(file: &Path, cx: &mut App) {
    if !file.exists()
        && let Err(error) = dinorex_ui::settings::files::write_safely(file, "{}\n")
    {
        eprintln!("dinorex: {} cannot be made: {error}", file.display());
    }
    open_file(file, cx);
}

/// The same for the folder of the themes.
pub fn open_themes_folder(folder: &Path, cx: &mut App) {
    if let Err(error) = std::fs::create_dir_all(folder) {
        eprintln!("dinorex: {} cannot be made: {error}", folder.display());
    }
    open_file(folder, cx);
}

/// `~/.config/dinorex/settings.json`.
pub fn short(file: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let inside = home.and_then(|home| file.strip_prefix(home).ok().map(Path::to_owned));
    match inside {
        Some(inside) => format!("~/{}", inside.display()),
        None => file.display().to_string(),
    }
}

/// Imports a theme, and uses it for light or for dark, as its background is. The user can give any
/// file: the windows do not wait for it.
pub fn import_theme(file: PathBuf, cx: &mut App) -> Task<Result<(), String>> {
    cx.spawn(async move |cx| {
        let folder = themes::themes_folder().ok_or("There is no folder for themes.")?;
        let theme = cx.background_spawn(async move { themes::import_theme(&file, &folder) });
        let theme = theme.await?;
        cx.update(|cx| {
            let (setting, name) = (theme_setting(theme.is_dark()), theme.name.clone());
            themes::add_theme(theme, cx);
            change_setting(setting, name.as_ref().into(), cx)
        })
    })
}

impl Screen {
    /// Files dropped on the settings, or chosen in the dialog.
    pub(super) fn import_themes(
        &mut self,
        files: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.problem = None;
        self.go(list::Page::Themes.into(), window, cx);
        cx.notify();
        let files = files.to_vec();
        cx.spawn(async move |this, cx| {
            for file in files {
                let imported = cx.update(|cx| import_theme(file, cx));
                if let Err(problem) = imported.await {
                    // It fails when the window has closed.
                    let _ = this.update(cx, |this, cx| {
                        this.problem = Some(problem.into());
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    pub(super) fn choose_themes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Import".into()),
        };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            let files = match chosen.await {
                Ok(Ok(Some(files))) => files,
                Ok(Err(error)) => {
                    let problem = format!("The file dialog does not open: {error}.");
                    let _ = this.update(cx, |this, cx| {
                        this.problem = Some(problem.into());
                        cx.notify();
                    });
                    return;
                }
                // Cancelled, or the app is closing.
                _ => return,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.import_themes(&files, window, cx)
            });
        })
        .detach();
    }
}

/// What helps to understand a problem. It has no names of sessions, folders or programs: the user
/// can paste it in public.
fn debug_info(cx: &App) -> String {
    let state = hosts::here(cx).map(|core| core.read(cx).state().clone());
    let state = state.unwrap_or_default();
    let server = state.server.as_ref();
    let server = server.map_or("not connected".to_owned(), |server| {
        format!("API {}", server.api_revision)
    });
    let system = |variable: &str| std::env::var(variable).unwrap_or_else(|_| "unknown".to_owned());
    let tabs: usize = state.sessions.iter().map(|it| it.windows.len()).sum();
    let mut text = format!(
        "dinorex {} (API {})\nRex server of this computer: {server}\nDesktop: {} ({})\nSessions: {}, tabs: {tabs}\n",
        env!("CARGO_PKG_VERSION"),
        rex_client::API_REVISION,
        system("XDG_CURRENT_DESKTOP"),
        system("XDG_SESSION_TYPE"),
        state.sessions.len(),
    );
    let now = Settings::get(cx);
    let changed = list::settings().filter(|setting| setting.is_ready());
    for setting in changed.filter(|setting| setting.is_changed(now)) {
        // A text of the user can be private.
        let value = match setting.control {
            list::Control::Text
            | list::Control::Origins
            | list::Control::Host
            | list::Control::Folder
            | list::Control::Shell => "changed".to_owned(),
            _ => setting.value(now).unwrap_or_default().to_string(),
        };
        // Writing to a string cannot fail.
        let _ = writeln!(text, "{}: {value}", setting.name);
    }
    let remote = hosts::list(cx).len().saturating_sub(1);
    let _ = writeln!(text, "Remote hosts: {remote}");
    let mistakes = keymap::get(cx).diagnostics().len();
    let _ = writeln!(text, "Mistakes in shortcuts: {mistakes}");
    text
}

pub fn copy_debug_info(window: &mut Window, cx: &mut App) {
    let mut text = debug_info(cx);
    if let Some(gpu) = window.gpu_specs() {
        let _ = writeln!(
            text,
            "Graphics: {}, {} {}",
            gpu.device_name, gpu.driver_name, gpu.driver_info
        );
    }
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}
