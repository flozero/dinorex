//! The files of the user: import, save and remove. Their folder is followed, so nothing else has
//! to know.

use super::{ThemeFile, Themes, ghostty, is_iterm, read_text, read_theme};
use crate::settings::files;
use crate::update_settings;
use gpui::{App, SharedString};
use std::path::Path;

/// Puts a theme of Ghostty or iTerm2 in the folder of the user, and gives it back. The error is a
/// sentence for the user.
pub fn import_theme(file: &Path, folder: &Path) -> Result<ThemeFile, String> {
    let theme = read_theme(file)?;
    if folder.join(theme.name.as_str()).exists() {
        return Err(format!("There is already a theme \"{}\".", theme.name));
    }
    write_theme(&theme, folder)
}

/// Writes a new theme in the folder, and gives it back with its file.
pub(super) fn write_theme(theme: &ThemeFile, folder: &Path) -> Result<ThemeFile, String> {
    let file = folder.join(theme.name.as_str());
    write(&file, &ghostty::write(theme))?;
    Ok(ThemeFile {
        file: Some(file),
        ..theme.clone()
    })
}

fn write(file: &Path, text: &str) -> Result<(), String> {
    files::write_safely(file, text)
        .map_err(|error| format!("The theme cannot be written: {error}."))
}

/// The text of a theme, in the format that we write.
fn text_of(file: &Path) -> Result<String, String> {
    match is_iterm(file) {
        true => Ok(ghostty::write(&read_theme(file)?)),
        false => read_text(file).map_err(|error| format!("The theme cannot be read: {error}.")),
    }
}

/// Writes a theme with new colors, and maybe another name: the settings follow it. What else is in
/// its file stays.
pub fn save_theme(
    theme: &ThemeFile,
    name: &str,
    changed: ThemeFile,
    folder: &Path,
    cx: &mut App,
) -> Result<(), String> {
    let old = theme.file.as_deref().filter(|old| old.exists());
    check_name(name, theme, Themes::get(cx))?;
    let saved = ThemeFile {
        name: name.to_owned().into(),
        ..changed
    };
    let file = match old {
        Some(old) if theme.name == name && !is_iterm(old) => old.to_owned(),
        _ => folder.join(name),
    };
    // It can have a mistake: it is then not one of the themes.
    if old != Some(&file) && file.exists() {
        return Err(format!("There is already a file \"{name}\"."));
    }
    let text = match old {
        Some(old) => ghostty::rewrite(&text_of(old)?, theme, &saved)?,
        None => ghostty::write(&saved),
    };
    write(&file, &text)?;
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
            ..ghostty::parse(name, &text)?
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
            let mut changed = theme.clone();
            changed.colors.background = 0x332211;
            let save =
                |name: &str, cx: &mut App| save_theme(&theme, name, changed.clone(), &folder, cx);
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

    /// Saves `Mine.conf` with another text color, once `edit` has changed the file by hand.
    fn save_after(edit: &str, name: &str, cx: &mut TestAppContext) -> (String, ThemeFile) {
        let folder = test_folder("by-hand");
        let file = folder.join("Mine.conf");
        std::fs::write(&file, MINE).unwrap();
        let theme = read_theme(&file).unwrap();
        std::fs::write(&file, edit).unwrap();
        cx.update(|cx| {
            crate::init(Settings::default(), cx);
            let mut changed = theme.clone();
            changed.colors.foreground = 0xabcdef;
            save_theme(&theme, name, changed, &folder, cx).unwrap();
        });
        let theme = read_folder(&folder).0.remove(0);
        let text = std::fs::read_to_string(theme.file.as_ref().unwrap()).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        (text, theme)
    }

    #[gpui::test]
    fn what_was_edited_by_hand_stays(cx: &mut TestAppContext) {
        let edit = "# Mine\nbackground = #111111\nforeground=ddeeff\nfont-size = 13\n";
        let (text, theme) = save_after(edit, "Mine", cx);
        assert!(text.contains("# Mine\nbackground = #111111\nforeground = #abcdef\nfont-size"));
        // It has no cursor: its color was the one of the text, and stays as the user saw it.
        assert_eq!(theme.colors.cursor, 0xddeeff);
        assert_eq!(theme.file.unwrap().file_name().unwrap(), "Mine.conf");
        // The same with another name.
        let (text, theme) = save_after(edit, "Yours", cx);
        assert!(text.starts_with("# Mine\nbackground = #111111\n"));
        assert_eq!(theme.name, "Yours");
    }

    #[gpui::test]
    fn a_file_with_a_mistake_is_not_written_over(cx: &mut TestAppContext) {
        let folder = test_folder("broken");
        let broken = folder.join("Broken");
        std::fs::write(&broken, "background = red\n").unwrap();
        cx.update(|cx| {
            crate::init(Settings::default(), cx);
            let theme = Themes::get(cx).find("Nord").unwrap().copy("Broken".into());
            let saved = save_theme(&theme, "Broken", theme.clone(), &folder, cx);
            assert!(saved.unwrap_err().contains("already"));
        });
        assert_eq!(
            std::fs::read_to_string(&broken).unwrap(),
            "background = red\n"
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
