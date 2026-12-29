//! The files of the user: import, save and remove. Their folder is followed, so nothing else has
//! to know.

use super::{ThemeFile, Themes, ghostty, read_theme};
use crate::settings::files;
use crate::{TerminalColors, update_settings};
use gpui::{App, SharedString};
use std::path::Path;

/// Puts a theme of Ghostty or iTerm2 in the folder of the user, and gives it back. The error is a
/// sentence for the user.
pub fn import_theme(file: &Path, folder: &Path) -> Result<ThemeFile, String> {
    let theme = read_theme(file)?;
    let copy = folder.join(theme.name.as_str());
    if copy.exists() {
        return Err(format!("There is already a theme \"{}\".", theme.name));
    }
    write(&copy, &theme)?;
    Ok(ThemeFile {
        file: Some(copy),
        ..theme
    })
}

fn write(file: &Path, theme: &ThemeFile) -> Result<(), String> {
    files::write_safely(file, &ghostty::write(theme))
        .map_err(|error| format!("The theme cannot be written: {error}."))
}

/// Writes a theme with new colors, and maybe another name: the settings follow it.
pub fn save_theme(
    theme: &ThemeFile,
    name: &str,
    colors: TerminalColors,
    folder: &Path,
    cx: &mut App,
) -> Result<(), String> {
    let old = theme.file.as_deref();
    check_name(name, theme, Themes::get(cx))?;
    let saved = ThemeFile {
        name: name.to_owned().into(),
        colors,
        ..theme.clone()
    };
    let file = folder.join(name);
    write(&file, &saved)?;
    if let Some(old) = old.filter(|old| **old != *file) {
        std::fs::remove_file(old)
            .map_err(|error| format!("The old file cannot be removed: {error}."))?;
    }
    if theme.name != name {
        rename_in_settings(&theme.name, &saved.name, cx);
    }
    add_theme(
        ThemeFile {
            file: Some(file),
            ..saved
        },
        cx,
    );
    Ok(())
}

/// Shows a theme that was just written, without waiting for the folder to tell.
pub fn add_theme(theme: ThemeFile, cx: &mut App) {
    let themes = cx.global_mut::<Themes>();
    themes.of_user.retain(|other| other.name != theme.name);
    themes.of_user.push(theme);
    themes
        .of_user
        .sort_by_key(|theme| theme.name.to_lowercase());
    crate::refresh_theme(cx);
}

fn check_name(name: &str, theme: &ThemeFile, themes: &Themes) -> Result<(), String> {
    if name.is_empty() {
        return Err("A theme needs a name.".to_owned());
    }
    if name.contains('/') || name.starts_with('.') || name.ends_with('~') || has_ending(name) {
        return Err(format!("A file cannot have the name \"{name}\"."));
    }
    let is_same = theme.file.is_some() && theme.name.to_lowercase() == name.to_lowercase();
    match themes.find(name) {
        Some(_) if !is_same => Err(format!("There is already a theme \"{name}\".")),
        _ => Ok(()),
    }
}

/// The name would not be read again as it is.
fn has_ending(name: &str) -> bool {
    let ending = Path::new(name).extension().and_then(|it| it.to_str());
    ending.is_some_and(|ending| ending == "new" || super::ENDINGS.contains(&ending))
}

fn rename_in_settings(old: &str, new: &SharedString, cx: &mut App) {
    update_settings(cx, |settings| {
        for theme in [&mut settings.light_theme, &mut settings.dark_theme] {
            if *theme == old {
                *theme = new.clone();
            }
        }
    });
}

/// Removes a theme of the user. Those of dinorex have no file, and stay.
pub fn remove_theme(theme: &ThemeFile) -> Result<(), String> {
    let Some(file) = &theme.file else {
        return Err(format!("\"{}\" comes with dinorex.", theme.name));
    };
    std::fs::remove_file(file).map_err(|error| format!("The theme cannot be removed: {error}."))
}

/// A name for a copy that no theme has.
pub fn free_name(name: &str, themes: &Themes) -> SharedString {
    let names = std::iter::once(format!("{name} Copy"));
    let mut names = names.chain((2..).map(|number| format!("{name} Copy {number}")));
    let free = names.find(|name| themes.find(name).is_none());
    free.unwrap_or_default().into()
}

#[cfg(test)]
mod tests {
    use super::super::read_folder;
    use super::*;
    use crate::Settings;
    use crate::settings::files::tests::test_folder;
    use gpui::TestAppContext;

    const MINE: &str = "background = #001122\nforeground = #ddeeff\npalette = 20=#00aa00\n";

    #[test]
    fn an_import_does_not_write_over_a_theme() {
        let folder = test_folder("import");
        let file = folder.join("Mine.conf");
        std::fs::write(&file, MINE).unwrap();
        let themes = folder.join("themes");
        assert_eq!(import_theme(&file, &themes).unwrap().name, "Mine");
        let again = import_theme(&file, &themes);
        assert!(again.unwrap_err().contains("already"));
        let (themes, _) = read_folder(&themes);
        assert_eq!(themes[0].colors.background, 0x001122);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[gpui::test]
    fn a_saved_theme_can_take_another_name(cx: &mut TestAppContext) {
        let folder = test_folder("save");
        std::fs::write(folder.join("Mine.conf"), MINE).unwrap();
        let theme = read_folder(&folder).0.remove(0);
        cx.update(|cx| {
            crate::init(Settings::default(), cx);
            update_settings(cx, |settings| settings.dark_theme = "Mine".into());
            let mut colors = theme.colors.clone();
            colors.background = 0x332211;
            let save =
                |name: &str, cx: &mut App| save_theme(&theme, name, colors.clone(), &folder, cx);
            for wrong in ["", "a/b", ".mine", "Mine.conf", "Nord"] {
                assert!(save(wrong, cx).is_err(), "{wrong}");
            }
            save("Yours", cx).unwrap();
            assert_eq!(Settings::get(cx).dark_theme, "Yours");
        });
        let (themes, _) = read_folder(&folder);
        assert_eq!(themes.len(), 1);
        assert_eq!(themes[0].name, "Yours");
        assert_eq!(themes[0].colors.background, 0x332211);
        assert!(themes[0].given.contains(&(20, 0x00aa00)));
        remove_theme(&themes[0]).unwrap();
        assert!(read_folder(&folder).0.is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_copy_has_a_free_name() {
        assert_eq!(free_name("Nord", &Themes::default()), "Nord Copy");
    }
}
