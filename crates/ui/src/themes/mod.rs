//! The themes: the ones of dinorex, the ones of the user, and the current one of Omarchy.
//!
//! - The user puts files in `~/.config/dinorex/themes`: themes of Ghostty, or `.itermcolors` files
//!   of iTerm2. The name of the file is the name of the theme. The folder is followed: a file
//!   that is edited shows at once. A theme of the user takes the place of ours with its name.
//! - [`import_theme`] puts a file from somewhere else in that folder.
//! - Omarchy keeps its current theme in a folder of its own. dinorex only reads it, when the
//!   setting `themes.system.omarchy` is on.
//!
//! The settings `themes.light.palette` and `themes.dark.palette` have the names. To try themes in
//! a list before one is chosen:
//!
//! ```ignore
//! for theme in Themes::get(cx).iter() { /* theme.name, theme.is_dark(), theme.colors */ }
//! preview_theme("Nord", cx);
//! cancel_preview(cx); // or keep_preview(cx)
//! ```

mod built_in;
mod extended;
mod ghostty;
mod ghostty_config;
mod iterm;
mod of_user;

pub(crate) use ghostty::color_of;
pub use ghostty_config::{FromGhostty, has_ghostty_config};
pub use of_user::{add_theme, free_name, import_theme, remove_theme, save_theme};

use crate::color::{hue, is_dark};
use crate::settings::files;
use crate::{ColorScheme, Settings, TerminalColors, Theme};
use futures::StreamExt;
use gpui::{App, AppContext, Global, SharedString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const DEFAULT_LIGHT: &str = "Dinorex Light";
pub const DEFAULT_DARK: &str = "Dinorex Dark";

#[derive(Clone, Debug, PartialEq)]
pub struct ThemeFile {
    pub name: SharedString,
    pub colors: TerminalColors,
    /// The numbered colors that the file has. Those from 16 replace the ones worked out.
    given: Vec<(u8, u32)>,
    /// `None` for the ones of dinorex.
    pub file: Option<PathBuf>,
}

/// What is wrong with a file of the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Mistake {
    /// A sentence for the user.
    pub text: String,
    pub file: PathBuf,
}

impl ThemeFile {
    /// Whether it goes with the dark themes.
    pub fn is_dark(&self) -> bool {
        is_dark(hue(self.colors.background))
    }

    /// Whether the theme chooses this color itself. The others follow the first 16.
    pub fn chooses(&self, index: u8) -> bool {
        self.given.iter().any(|(given, _)| *given == index)
    }

    /// A color from 16 to 255. `None`: it follows the first 16 again.
    pub fn set_numbered(&mut self, index: u8, color: Option<u32>) {
        self.given.retain(|(given, _)| *given != index);
        self.given.extend(color.map(|color| (index, color)));
    }

    /// The same colors under another name, without a file yet.
    pub fn copy(&self, name: SharedString) -> Self {
        Self {
            name,
            file: None,
            ..self.clone()
        }
    }
}

/// The global with every theme that can be chosen.
pub struct Themes {
    ours: Vec<ThemeFile>,
    of_user: Vec<ThemeFile>,
    omarchy: Option<ThemeFile>,
    /// The one of the editor, on every terminal until it is saved.
    draft: Option<ThemeFile>,
    mistakes: Vec<Mistake>,
}

impl Global for Themes {}

impl Default for Themes {
    /// Only the themes of dinorex.
    fn default() -> Self {
        let default = |name: &'static str, colors: &TerminalColors| ThemeFile {
            name: name.into(),
            colors: colors.clone(),
            given: Vec::new(),
            file: None,
        };
        let mut ours = vec![
            default(DEFAULT_DARK, &TerminalColors::DARK),
            default(DEFAULT_LIGHT, &TerminalColors::LIGHT),
        ];
        ours.extend(built_in::all());
        Self {
            ours,
            of_user: Vec::new(),
            omarchy: None,
            draft: None,
            mistakes: Vec::new(),
        }
    }
}

impl Themes {
    pub fn get(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    /// The ones of the user first. A name is there once.
    pub fn iter(&self) -> impl Iterator<Item = &ThemeFile> {
        let is_free = |theme: &&ThemeFile| find(&self.of_user, &theme.name).is_none();
        self.of_user.iter().chain(self.ours.iter().filter(is_free))
    }

    /// Capital letters do not count.
    pub fn find(&self, name: &str) -> Option<&ThemeFile> {
        find(&self.of_user, name).or_else(|| find(&self.ours, name))
    }

    pub fn has_omarchy(&self) -> bool {
        self.omarchy.is_some()
    }

    pub fn mistakes(&self) -> &[Mistake] {
        &self.mistakes
    }

    /// The colors that the settings ask for. A theme that is gone leaves its place to the default.
    pub(crate) fn chosen(&self, settings: &Settings, dark: bool) -> TerminalColors {
        let (name, has_extended) = match dark {
            true => (&settings.dark_theme, settings.dark_extended_palette),
            false => (&settings.light_theme, settings.light_extended_palette),
        };
        let of_system = self.omarchy.as_ref();
        let of_system = of_system.filter(|_| settings.follow_omarchy);
        let theme = self.draft.as_ref().or(of_system);
        let Some(theme) = theme.or_else(|| self.find(name)) else {
            return TerminalColors::default_for(dark).clone();
        };
        let mut colors = theme.colors.clone();
        let others = match has_extended {
            true => extended::extended(&colors, &theme.given),
            false => extended::usual(&theme.given),
        };
        colors.others = Some(Arc::new(others));
        colors
    }
}

fn find<'a>(themes: &'a [ThemeFile], name: &str) -> Option<&'a ThemeFile> {
    let name = name.to_lowercase();
    themes
        .iter()
        .find(|theme| theme.name.to_lowercase() == name)
}

/// Shows a theme before the user chooses it, in the place of the light or the dark one: the one
/// that is on screen. See [`crate::cancel_preview`] and [`crate::keep_preview`].
pub fn preview_theme(name: &str, cx: &mut App) {
    let dark = Theme::get(cx).dark;
    crate::preview_settings(cx, |settings| use_theme(settings, name, dark));
}

/// The same for the light or the dark one, whatever is on screen: the window turns light or dark
/// until the end of the preview.
pub fn try_theme(name: &str, dark: bool, cx: &mut App) {
    crate::preview_settings(cx, |settings| {
        use_theme(settings, name, dark);
        settings.color_scheme = match dark {
            true => ColorScheme::Dark,
            false => ColorScheme::Light,
        };
    });
}

fn use_theme(settings: &mut Settings, name: &str, dark: bool) {
    let name = SharedString::from(name.to_owned());
    settings.follow_omarchy = false;
    match dark {
        true => settings.dark_theme = name,
        false => settings.light_theme = name,
    }
}

/// Shows the colors of a theme that is not saved yet. `None` ends it.
pub fn show_draft(draft: Option<ThemeFile>, cx: &mut App) {
    cx.global_mut::<Themes>().draft = draft;
    crate::refresh_theme(cx);
}

/// Where the themes of the user are.
pub fn themes_folder() -> Option<PathBuf> {
    Some(files::config_folder()?.join("themes"))
}

/// The endings that are not a part of the name. Themes of Ghostty often have none.
const ENDINGS: [&str; 5] = ["itermcolors", "conf", "theme", "ghostty", "txt"];

/// In bytes. A theme has a few thousand, and the user can drop any file.
const LARGEST: u64 = 1 << 20;

fn read_text(file: &Path) -> io::Result<String> {
    let about = std::fs::metadata(file)?;
    if !about.is_file() {
        return Err(io::Error::other("it is not a file"));
    }
    if about.len() > LARGEST {
        return Err(io::Error::other("it is too large for a theme"));
    }
    std::fs::read_to_string(file)
}

fn is_iterm(file: &Path) -> bool {
    file.extension()
        .is_some_and(|ending| ending == "itermcolors")
}

fn read_theme(file: &Path) -> Result<ThemeFile, String> {
    let ending = file.extension().and_then(|ending| ending.to_str());
    let ending = ending.filter(|ending| ENDINGS.contains(ending));
    let name = match ending {
        Some(_) => file.file_stem(),
        None => file.file_name(),
    };
    let name = name.unwrap_or_default().to_string_lossy();
    let text = read_text(file)
        .map_err(|error| format!("The theme \"{name}\" cannot be read: {error}."))?;
    let theme = match is_iterm(file) {
        true => iterm::parse(&name, &text),
        false => ghostty::parse(&name, &text),
    };
    Ok(ThemeFile {
        file: Some(file.to_owned()),
        ..theme?
    })
}

/// The themes of a folder by name, and what is wrong with the others.
fn read_folder(folder: &Path) -> (Vec<ThemeFile>, Vec<Mistake>) {
    let (mut themes, mut mistakes) = (Vec::new(), Vec::new());
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let file = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // Files that hide, copies of editors, and ours that are not finished.
        let is_other = name.starts_with('.') || name.ends_with('~') || name.ends_with(".new");
        if is_other || !file.is_file() {
            continue;
        }
        match read_theme(&file) {
            Ok(theme) => themes.push(theme),
            Err(text) => mistakes.push(Mistake { text, file }),
        }
    }
    themes.sort_by_key(|theme| theme.name.to_lowercase());
    (themes, mistakes)
}

/// Reads the themes of the user, then follows their folder. Call it once, after `init`.
pub fn follow_themes_folder(folder: PathBuf, cx: &mut App) {
    if let Err(error) = std::fs::create_dir_all(&folder) {
        return log::warn!("{} cannot be made: {error}", folder.display());
    }
    follow(folder, cx, read_folder, |themes, (of_user, mistakes)| {
        for mistake in &mistakes {
            log::warn!("{}", mistake.text);
        }
        themes.of_user = of_user;
        themes.mistakes = mistakes;
    });
}

/// Where Omarchy keeps its current theme.
pub fn omarchy_folder() -> Option<PathBuf> {
    Some(files::folder("XDG_STATE_HOME", ".local/state")?.join("omarchy/current"))
}

/// Reads the current theme of Omarchy, then follows it. Nothing happens without Omarchy.
pub fn follow_omarchy_theme(folder: PathBuf, cx: &mut App) {
    if !folder.is_dir() {
        return;
    }
    // `theme` in it is replaced as a whole.
    let read = |folder: &Path| {
        let text = read_text(&folder.join("theme/ghostty.conf")).ok()?;
        Some(ghostty::parse("Omarchy", &text))
    };
    follow(folder, cx, read, |themes, theme| match theme {
        Some(Ok(theme)) => themes.omarchy = Some(theme),
        Some(Err(mistake)) => log::warn!("{mistake}"),
        // Between two themes: the last one stays.
        None => {}
    });
}

/// Reads themes now, and again in the background each time something changes in the folder.
fn follow<T: Send + 'static>(
    folder: PathBuf,
    cx: &mut App,
    read: fn(&Path) -> T,
    keep: impl Fn(&mut Themes, T) + 'static,
) {
    let show = move |found: T, cx: &mut App| {
        keep(cx.global_mut::<Themes>(), found);
        crate::refresh_theme(cx);
    };
    show(read(&folder), cx);
    let mut changes = match files::watch(std::slice::from_ref(&folder)) {
        Ok(changes) => changes,
        Err(error) => return log::warn!("{} is not watched: {error}", folder.display()),
    };
    cx.spawn(async move |cx| {
        while changes.next().await.is_some() {
            let folder = folder.clone();
            let found = cx.background_spawn(async move { read(&folder) }).await;
            cx.update(|cx| show(found, cx));
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::files::tests::test_folder;
    use crate::{cancel_preview, update_settings};
    use gpui::TestAppContext;
    use std::time::{Duration, Instant};

    const MINE: &str = "background = #001122\nforeground = #ddeeff\n";

    #[track_caller]
    fn wait(cx: &mut TestAppContext, background: u32) {
        let start = Instant::now();
        while cx.update(|cx| Theme::get(cx).terminal.background) != background {
            assert!(start.elapsed() < Duration::from_secs(5), "it never came");
            std::thread::sleep(Duration::from_millis(5));
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn an_edited_theme_shows_at_once(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let folder = test_folder("themes");
        cx.update(|cx| {
            crate::init(Settings::default(), cx);
            follow_themes_folder(folder.clone(), cx);
            update_settings(cx, |settings| {
                settings.light_theme = "mine".into();
                settings.dark_theme = "mine".into();
            });
        });
        // Not there yet: the default one.
        assert!(cx.update(|cx| Theme::get(cx).terminal.background) != 0x001122);
        std::fs::write(folder.join("Mine"), MINE).unwrap();
        wait(cx, 0x001122);
        std::fs::write(folder.join("Mine"), MINE.replace("001122", "332211")).unwrap();
        wait(cx, 0x332211);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[gpui::test]
    fn omarchy_is_followed_only_when_asked(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let folder = test_folder("omarchy");
        let write = |name: &str, text: &str| {
            std::fs::create_dir(folder.join(name)).unwrap();
            std::fs::write(folder.join(name).join("ghostty.conf"), text).unwrap();
        };
        write("theme", MINE);
        cx.update(|cx| {
            crate::init(Settings::default(), cx);
            follow_omarchy_theme(folder.clone(), cx);
            assert_ne!(Theme::get(cx).terminal.background, 0x001122);
            update_settings(cx, |settings| settings.follow_omarchy = true);
            assert_eq!(Theme::get(cx).terminal.background, 0x001122);
            assert!(Theme::get(cx).dark);
        });
        // As Omarchy does it: another folder takes the place.
        write("next", "background = #fafafa\nforeground = #101010\n");
        std::fs::remove_dir_all(folder.join("theme")).unwrap();
        std::fs::rename(folder.join("next"), folder.join("theme")).unwrap();
        wait(cx, 0xfafafa);
        assert!(!cx.update(|cx| Theme::get(cx).dark));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[gpui::test]
    fn a_theme_is_tried_and_put_back(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init(Settings::default(), cx);
            let before = Theme::get(cx).clone();
            preview_theme("nord", cx);
            assert_eq!(Theme::get(cx).terminal.background, 0x2e3440);
            preview_theme("Dracula", cx);
            assert_eq!(Theme::get(cx).terminal.background, 0x282a36);
            cancel_preview(cx);
            assert_eq!(*Theme::get(cx), before);
        });
    }

    #[test]
    fn a_folder_is_read_and_its_mistakes_are_told() {
        let folder = test_folder("folder");
        std::fs::write(folder.join("Mine.conf"), MINE).unwrap();
        std::fs::write(folder.join("v1.2"), MINE).unwrap();
        std::fs::write(folder.join("bad.itermcolors"), "<plist>").unwrap();
        std::fs::write(folder.join(".hidden"), "").unwrap();
        let (themes, mistakes) = read_folder(&folder);
        let names: Vec<_> = themes.iter().map(|theme| theme.name.as_str()).collect();
        assert_eq!(names, ["Mine", "v1.2"]);
        assert_eq!(mistakes.len(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_small_files_are_read() {
        let folder = test_folder("large");
        let file = std::fs::File::create(folder.join("Large")).unwrap();
        file.set_len(LARGEST + 1).unwrap();
        let (themes, mistakes) = read_folder(&folder);
        assert!(themes.is_empty());
        assert!(mistakes[0].text.contains("too large"), "{mistakes:?}");
        assert!(read_theme(&folder).unwrap_err().contains("not a file"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
