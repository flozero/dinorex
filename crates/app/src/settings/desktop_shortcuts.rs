//! The shortcuts that work from any app. On Wayland they belong to the compositor, so this shows
//! the lines to add to its configuration. dinorex never writes there itself.

use super::screen::row_button;
use dinorex_ui::controls::{card, card_section, setting_row};
use gpui::{AnyElement, ClipboardItem, IntoElement, ParentElement};
use std::path::{Path, PathBuf};

/// What a line runs, and keys that Hyprland and Omarchy leave free.
const SHORTCUTS: [(&str, &str, &str); 2] = [
    ("Toggle Quick Terminal", "T", "--quick-terminal"),
    ("Toggle Visibility", "H", "--toggle"),
];

/// Hyprland has two languages for its configuration.
#[derive(Clone, Copy)]
enum Language {
    Lua,
    Conf,
}

impl Language {
    fn of_the_user() -> Self {
        let folder = dinorex_ui::settings::files::config_folder();
        // Ours is beside it.
        let folder = folder.and_then(|folder| Some(folder.parent()?.join("hypr")));
        let has = |name: &str| {
            let folder = folder.as_ref();
            folder.is_some_and(|folder| folder.join(name).exists())
        };
        match has("hyprland.conf") && !has("hyprland.lua") {
            true => Self::Conf,
            false => Self::Lua,
        }
    }

    fn file(self) -> &'static str {
        match self {
            Self::Lua => "hyprland.lua",
            Self::Conf => "hyprland.conf",
        }
    }

    fn line(self, key: &str, command: &str) -> String {
        match self {
            Self::Lua => {
                format!("hl.bind(\"SUPER + ALT + {key}\", hl.dsp.exec_cmd(\"{command}\"))")
            }
            Self::Conf => format!("bind = SUPER ALT, {key}, exec, {command}"),
        }
    }
}

pub fn desktop_shortcuts() -> AnyElement {
    let language = Language::of_the_user();
    let program = program();
    let rows = SHORTCUTS.map(|(title, key, flag)| {
        let line = language.line(key, &format!("{program} {flag}"));
        let copied = line.clone();
        let copy = row_button(flag, "Copy", move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        });
        setting_row(title).about(line).control(copy)
    });
    let title = format!("Shortcuts, for {}", language.file());
    card_section(title, card().children(rows)).into_any_element()
}

fn program() -> String {
    match program_path() {
        Some(program) if is_plain(&program) => program.display().to_string(),
        _ => "dinorex".to_owned(),
    }
}

/// The desktop may look for programs in fewer folders than a shell: the whole path is safer.
pub fn program_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut found = std::env::split_paths(&path).map(|folder| folder.join("dinorex"));
    let installed = found.find(|program| program.is_file());
    // An update can have taken the program away.
    let own = || std::env::current_exe().ok().filter(|own| own.is_file());
    installed.or_else(own)
}

/// Whether it needs no quotes in a configuration, nor in the shell that runs the line.
fn is_plain(path: &Path) -> bool {
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "/._-+".contains(letter);
    path.to_str().is_some_and(|path| path.chars().all(is_plain))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_for_each_language() {
        assert_eq!(
            Language::Lua.line("T", "dinorex --toggle"),
            r#"hl.bind("SUPER + ALT + T", hl.dsp.exec_cmd("dinorex --toggle"))"#
        );
        assert_eq!(
            Language::Conf.line("T", "dinorex --toggle"),
            "bind = SUPER ALT, T, exec, dinorex --toggle"
        );
    }

    #[test]
    fn a_path_that_needs_quotes_is_left_out() {
        assert!(is_plain(Path::new("/home/me/.local/bin/dinorex")));
        assert!(!is_plain(Path::new("/home/me/my apps/dinorex")));
        assert!(!is_plain(Path::new("/tmp/$(id)/dinorex")));
    }
}
