//! What dinorex can take from the settings of Ghostty: its colors, its fonts and their size. The
//! files of Ghostty are only read, and only when the user asks for it.

use super::ghostty::{self, Parts};
use super::{ThemeFile, Themes, of_user, read_text};
use crate::settings::files;
use crate::update_settings;
use gpui::{App, SharedString, px};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Files that name others: more than anyone has.
const MOST_FILES: usize = 50;
/// The same height on screen. Ghostty has 96 dots per inch on Linux, dinorex 72 as on a Mac.
const POINT: f32 = 96. / 72.;

fn folder() -> Option<PathBuf> {
    Some(files::folder("XDG_CONFIG_HOME", ".config")?.join("ghostty"))
}

/// Newer versions of Ghostty read both, in this order.
fn main_files(folder: &Path) -> impl Iterator<Item = PathBuf> {
    let files = ["config", "config.ghostty"].map(|name| folder.join(name));
    files.into_iter().filter(|file| file.is_file())
}

/// Whether Ghostty has settings on this computer. It reads nothing.
pub fn has_ghostty_config() -> bool {
    folder().is_some_and(|folder| main_files(&folder).next().is_some())
}

/// What the settings of Ghostty have.
#[derive(Debug, Default, PartialEq)]
pub struct FromGhostty {
    /// One theme, or one for light and one for dark.
    pub themes: Vec<ThemeFile>,
    /// The first one is the main one.
    pub fonts: Vec<String>,
    /// As dinorex counts it.
    pub font_size: Option<f32>,
    /// Sentences on what could not be read.
    pub problems: Vec<String>,
}

impl FromGhostty {
    /// Reads the files. Not for the thread of the interface.
    pub fn read() -> Result<Self, String> {
        let folder = folder().ok_or("There is no home folder.")?;
        // Where Ghostty puts its own themes.
        let places = [folder.join("themes"), "/usr/share/ghostty/themes".into()];
        let files = main_files(&folder).collect();
        let mut found = Self::read_files(files, &places)?;
        found.name_fonts();
        Ok(found)
    }

    fn read_files(main: Vec<PathBuf>, places: &[PathBuf]) -> Result<Self, String> {
        let mut found = Self::default();
        let lines = lines(main, &mut found.problems)?;
        let mut theme = String::new();
        let mut has_colors = false;
        for (key, value) in &lines {
            match key.as_str() {
                "theme" => theme = value.clone(),
                // An empty one forgets those before.
                "font-family" if value.is_empty() => found.fonts.clear(),
                "font-family" => found.fonts.push(value.clone()),
                "font-size" => found.font_size = value.parse().ok().map(|size: f32| size * POINT),
                key => has_colors |= COLORS.contains(&key),
            }
        }
        if theme.is_empty() && !has_colors {
            return Ok(found);
        }
        for name in names(&theme) {
            let mut parts = Parts::of_ghostty();
            if let Err(problem) = take_theme(name, places, &mut parts) {
                found.problems.push(problem);
                continue;
            }
            for (key, value) in &lines {
                if !parts.set(key, value) {
                    let problem = format!("\"{value}\" of Ghostty is not a color.");
                    found.problems.push(problem);
                }
            }
            let name = Path::new(name).file_name().unwrap_or_default();
            let name = match name.to_string_lossy() {
                name if name.is_empty() => "Ghostty".into(),
                name if has_colors => format!("{name} Ghostty"),
                name => name.into_owned(),
            };
            found.themes.extend(parts.theme(&name));
        }
        found.problems.dedup();
        Ok(found)
    }

    /// Ghostty knows a font by all its names, and the system by one.
    fn name_fonts(&mut self) {
        let mut known = Vec::new();
        for font in std::mem::take(&mut self.fonts) {
            match real_name(&font) {
                Some(name) if known.contains(&name) => {}
                Some(name) => known.push(name),
                None => {
                    let problem = format!("The font \"{font}\" is not on this computer.");
                    self.problems.push(problem);
                }
            }
        }
        self.fonts = known;
    }

    pub fn is_empty(&self) -> bool {
        self.themes.is_empty() && self.fonts.is_empty() && self.font_size.is_none()
    }

    /// Puts the themes in the folder of the user, and chooses all of it.
    pub fn apply(self, folder: &Path, cx: &mut App) -> Result<(), String> {
        let mut themes = Vec::new();
        for theme in self.themes {
            themes.push(keep(theme, folder, cx)?);
        }
        let mut fonts = self.fonts.iter().map(SharedString::from);
        let main = fonts.next();
        let others = self.fonts.get(1..).unwrap_or_default().join(", ");
        update_settings(cx, |settings| {
            // As in Ghostty: one theme is for light and dark windows, dark or not.
            if let (Some(light), Some(dark)) = (themes.first(), themes.last()) {
                settings.light_theme = light.clone();
                settings.dark_theme = dark.clone();
                settings.follow_omarchy = false;
            }
            if let Some(font) = &main {
                settings.terminal_font = font.clone();
                settings.terminal_fallback_fonts = others.clone().into();
            }
            if let Some(size) = self.font_size {
                settings.terminal_font_size = px(size.round().clamp(1., 255.));
            }
        });
        Ok(())
    }
}

const COLORS: [&str; 7] = [
    "palette",
    "foreground",
    "background",
    "cursor-color",
    "cursor-text",
    "selection-background",
    "selection-foreground",
];

/// The lines of the files, then those of the files that they name: the last one wins.
fn lines(main: Vec<PathBuf>, problems: &mut Vec<String>) -> Result<Vec<(String, String)>, String> {
    let mut waiting: VecDeque<_> = main.into();
    let mut read = Vec::new();
    let mut lines = Vec::new();
    while let Some(file) = waiting.pop_front() {
        // A file can name itself, through another one.
        if read.contains(&file) || read.len() == MOST_FILES {
            continue;
        }
        let name = file.display();
        let text = read_text(&file).map_err(|error| format!("{name} cannot be read: {error}."));
        let is_first = read.is_empty();
        read.push(file.clone());
        let text = match text {
            Ok(text) => text,
            Err(problem) if is_first => return Err(problem),
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        for (key, value) in text.lines().filter_map(ghostty::entry) {
            if key == "config-file" {
                waiting.extend(included(value, &file));
            } else {
                lines.push((key.to_owned(), value.to_owned()));
            }
        }
    }
    Ok(lines)
}

/// The file that this one names. `None` for one that may be missing, and is.
fn included(name: &str, from: &Path) -> Option<PathBuf> {
    let may_miss = name.starts_with('?');
    let name = name.trim_start_matches('?').trim_matches('"');
    if name.is_empty() {
        return None;
    }
    let path = match (name.strip_prefix("~/"), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => from.parent()?.join(name),
    };
    (!may_miss || path.exists()).then_some(path)
}

/// `Name`, or `light:Name,dark:Other`: the light one is then the first.
fn names(theme: &str) -> Vec<&str> {
    let of = |kind: &str| {
        let mut parts = theme.split(',').map(str::trim);
        parts
            .find_map(|part| part.strip_prefix(kind))
            .map(str::trim)
    };
    match (of("light:"), of("dark:")) {
        (Some(light), Some(dark)) if light != dark => vec![light, dark],
        (Some(both), _) => vec![both],
        _ => vec![theme],
    }
}

/// Puts the colors of a theme of Ghostty over the ones it has without. An empty name is no theme.
fn take_theme(name: &str, places: &[PathBuf], parts: &mut Parts) -> Result<(), String> {
    if name.is_empty() {
        return Ok(());
    }
    // An absolute path stays as it is.
    let mut files = places.iter().map(|place| place.join(name));
    let file = files.find(|file| file.is_file());
    let file = file.ok_or(format!("Ghostty has no theme \"{name}\"."))?;
    let text = read_text(&file);
    let text = text.map_err(|error| format!("The theme \"{name}\" cannot be read: {error}."))?;
    for (key, value) in text.lines().filter_map(ghostty::entry) {
        parts.set(key, value);
    }
    Ok(())
}

/// The name that the system lists for a font. `None` when it is not there.
fn real_name(font: &str) -> Option<String> {
    let pattern = font.replace(['\\', ':', '-', ','], " ");
    let listed = Command::new("fc-list")
        .args([&format!(":family={pattern}"), "family"])
        .output();
    let Ok(listed) = listed else {
        // Without the command, nobody knows: the name is as good as it gets.
        return Some(font.to_owned());
    };
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    // Every name of the family, the usual one first.
    let name = listed.lines().next()?.split(',').next()?;
    Some(name.replace('\\', ""))
}

/// The name of the theme, once it is one of dinorex. It takes another one when a different theme
/// has its name.
fn keep(theme: ThemeFile, folder: &Path, cx: &mut App) -> Result<SharedString, String> {
    let names = (2..).map(|number| SharedString::from(format!("{} {number}", theme.name)));
    for name in std::iter::once(theme.name.clone()).chain(names) {
        match Themes::get(cx).find(&name) {
            // dinorex has many themes of Ghostty, with hardly another selection.
            Some(known) if known.file.is_none() || known.colors == theme.colors => return Ok(name),
            Some(_) => continue,
            None if folder.join(name.as_str()).exists() => continue,
            None => {}
        }
        let kept = of_user::write_theme(&theme.copy(name.clone()), folder)?;
        of_user::add_theme(kept, cx);
        return Ok(name);
    }
    unreachable!("there is always one more number")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::files::tests::test_folder;

    fn read(folder: &Path) -> FromGhostty {
        let main = main_files(folder).collect();
        FromGhostty::read_files(main, &[folder.join("themes")]).unwrap()
    }

    #[test]
    fn included_files_come_after_and_win() {
        let folder = test_folder("ghostty-includes");
        std::fs::create_dir_all(folder.join("themes")).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write(
            "config",
            "config-file = more\nconfig-file = ?missing\nfont-family = Old\nfont-size = 9\n\
             # font-size = 1\nfont-family = \"\"\nfont-family = \"One Mono\"\n",
        );
        write(
            "more",
            "config-file = config\ntheme = light:Day, dark:Night\nfont-family = Two\n\
             font-size = 12\nbackground = #010203\n",
        );
        write("themes/Day", "foreground = #111111\npalette = 1=#aa0000\n");
        write(
            "themes/Night",
            "foreground = #eeeeee\nbackground = #000000\n",
        );
        let found = read(&folder);
        assert_eq!(found.problems, Vec::<String>::new());
        assert_eq!(found.fonts, ["One Mono", "Two"]);
        assert_eq!(found.font_size, Some(16.));
        let names = found.themes.iter().map(|theme| theme.name.as_str());
        assert_eq!(names.collect::<Vec<_>>(), ["Day Ghostty", "Night Ghostty"]);
        let day = &found.themes[0].colors;
        // The settings win over the theme, and the theme over Ghostty.
        assert_eq!((day.background, day.foreground), (0x010203, 0x111111));
        assert_eq!((day.ansi[1], day.ansi[2]), (0xaa0000, 0xb5bd68));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[gpui::test]
    fn a_theme_is_kept_once(cx: &mut gpui::TestAppContext) {
        let folder = test_folder("ghostty-keep");
        std::fs::create_dir_all(&folder).unwrap();
        let theme = |background: &str| {
            let text = format!("background = {background}\nforeground = #ffffff");
            ghostty::parse("Mine", &text).unwrap()
        };
        cx.update(|cx| {
            crate::init(crate::Settings::default(), cx);
            for (background, name) in [("#111", "Mine"), ("#222", "Mine 2"), ("#111", "Mine")] {
                assert_eq!(keep(theme(background), &folder, cx).unwrap(), name);
            }
            // The one of dinorex does.
            let nord = theme("#333").copy("Nord".into());
            assert_eq!(keep(nord, &folder, cx).unwrap(), "Nord");
        });
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[gpui::test]
    fn one_theme_shows_in_every_window(cx: &mut gpui::TestAppContext) {
        let folder = test_folder("ghostty-one");
        std::fs::create_dir_all(&folder).unwrap();
        let found = |names: &[&str]| FromGhostty {
            themes: names
                .iter()
                .map(|name| ghostty::parse(name, "background = #111\nforeground = #fff").unwrap())
                .collect(),
            ..FromGhostty::default()
        };
        cx.update(|cx| {
            crate::init(crate::Settings::default(), cx);
            for (names, light, dark) in [(&["A"][..], "A", "A"), (&["B", "C"], "B", "C")] {
                found(names).apply(&folder, cx).unwrap();
                let settings = crate::Settings::get(cx);
                assert_eq!(
                    (&*settings.light_theme, &*settings.dark_theme),
                    (light, dark)
                );
            }
        });
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_missing_is_told() {
        let folder = test_folder("ghostty-missing");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("config"), "theme = Nope\nconfig-file = gone\n").unwrap();
        let found = read(&folder);
        assert!(found.themes.is_empty());
        assert_eq!(found.problems.len(), 2);
        std::fs::write(folder.join("config"), "window-decoration = none\n").unwrap();
        assert!(read(&folder).is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn one_theme_can_be_for_both() {
        assert_eq!(names("Nord"), ["Nord"]);
        assert_eq!(names("dark:B,light:A"), ["A", "B"]);
        assert_eq!(names("dark:A,light:A"), ["A"]);
        assert_eq!(names(""), [""]);
    }
}
