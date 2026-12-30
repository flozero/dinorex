//! Every setting of the Mac app that makes sense on Linux, by page and by section.
//!
//! The names are the ones of the actions `client.setting.*` of the server, without that prefix.
//! Where the Mac app has no action, the name is ours. The texts are ours too.
//!
//! What only shows a state or opens a page is not here: devices, versions, agents, Tailscale.

mod interface;
mod other;
mod tabs_and_panes;
mod terminal;
mod themes;

use super::{Choice, Settings};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    /// About the server.
    Server,
    /// Opened from Server. It has no settings.
    Diagnostics,
    General,
    RemoteHosts,
    Interface,
    /// Opened from Interface.
    Tabs,
    Panes,
    Themes,
    Terminal,
    /// Opened from Terminal.
    Fonts,
    /// Every action and its keys. It has no settings.
    Shortcuts,
    /// Rex for the coding agents. It has no settings: the agents keep theirs.
    Integrations,
    Notifications,
    QuickTerminal,
    Developer,
}

impl Page {
    /// In the order of the Mac app, with the groups of its list.
    pub const GROUPS: [&[Self]; 5] = [
        &[Self::Server, Self::Diagnostics],
        &[Self::General, Self::RemoteHosts],
        &[Self::Interface, Self::Tabs, Self::Panes, Self::Themes],
        &[
            Self::Terminal,
            Self::Fonts,
            Self::Shortcuts,
            Self::Integrations,
            Self::Notifications,
            Self::QuickTerminal,
        ],
        &[Self::Developer],
    ];

    pub fn all() -> impl Iterator<Item = Self> {
        Self::GROUPS.into_iter().flatten().copied()
    }

    /// The page that opens this one. `None` for the ones of the list.
    pub fn parent(self) -> Option<Self> {
        match self {
            Self::Diagnostics => Some(Self::Server),
            Self::Tabs | Self::Panes => Some(Self::Interface),
            Self::Fonts => Some(Self::Terminal),
            _ => None,
        }
    }

    /// Whether there is something on it now.
    pub fn is_ready(self) -> bool {
        let has_no_settings = matches!(
            self,
            Self::Server | Self::Diagnostics | Self::Shortcuts | Self::Integrations
        );
        has_no_settings || settings_of(self).next().is_some()
    }

    /// For links and scripts.
    pub fn name(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Diagnostics => "diagnostics",
            Self::General => "general",
            Self::RemoteHosts => "remote_hosts",
            Self::Interface => "interface",
            Self::Tabs => "tabs",
            Self::Panes => "panes",
            Self::Themes => "themes",
            Self::Terminal => "terminal",
            Self::Fonts => "fonts",
            Self::Shortcuts => "shortcuts",
            Self::Integrations => "integrations",
            Self::Notifications => "notifications",
            Self::QuickTerminal => "quick_terminal",
            Self::Developer => "developer",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Server => "Server",
            Self::Diagnostics => "Diagnostics",
            Self::General => "General",
            Self::RemoteHosts => "Remote Hosts",
            Self::Interface => "Interface",
            Self::Tabs => "Tabs",
            Self::Panes => "Panes",
            Self::Themes => "Themes",
            Self::Terminal => "Terminal",
            Self::Fonts => "Fonts",
            Self::Shortcuts => "Shortcuts",
            Self::Integrations => "Integrations",
            Self::Notifications => "Notifications",
            Self::QuickTerminal => "Quick Terminal",
            Self::Developer => "Developer",
        }
    }
}

/// Settings that are together on a page.
#[derive(Debug)]
pub struct Section {
    pub page: Page,
    pub title: &'static str,
    pub settings: &'static [Setting],
    /// The page that a last row opens.
    pub more: Option<Page>,
}

#[derive(Clone, Copy, Debug)]
pub struct Setting {
    /// In the file and in scripts.
    pub name: &'static str,
    pub title: &'static str,
    /// Empty when the title says it all.
    pub description: &'static str,
    /// Other words that find it.
    pub words: &'static str,
    /// Its entry in `features/`, without `setting:setting-`. Empty for a setting of ours.
    pub feature: &'static str,
    pub control: Control,
    pub checked: Checked,
    pub field: Field,
    /// Whether it does something with these settings. Its row is hidden when it does not.
    pub applies: fn(&Settings) -> bool,
}

/// What the user changes it with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Switch,
    Choices(&'static [Choice]),
    /// The same, shown as round samples: the ones of [`crate::HighlightColor`].
    Colors(&'static [Choice]),
    Number(Range),
    /// A number from 0 to 1, shown as a percentage.
    Share,
    Text,
    /// The id or the name of a remote host, or nothing for this computer.
    Host,
    /// The path of a folder, or nothing.
    Folder,
    /// A command, or nothing for the shell of the user.
    Shell,
    /// The name of a font family, or nothing.
    Font,
    /// The name of a face of the terminal font, or nothing.
    FontStyle,
    /// Names of font families with commas, the first ones first.
    Fonts,
    /// Words with commas that something else adds. The user only removes them.
    Words,
    /// Web origins with commas.
    Origins,
    /// The names of the buttons that are hidden, with commas.
    Buttons(&'static [Choice]),
    /// The name of a theme.
    Theme {
        dark: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// `pt`, `s`, `%`, or nothing. With `%` the value is a part: 0.2 is 20%.
    pub unit: &'static str,
}

/// Where the default value comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    /// The Mac app has the same, and this says so.
    By(&'static str),
    /// To compare with the Mac app.
    Guess,
}

#[derive(Clone, Copy, Debug)]
pub enum Field {
    Ready {
        get: fn(&Settings) -> Value,
        /// False for a value of another kind.
        set: fn(&mut Settings, &Value) -> bool,
    },
    /// Nothing reads it yet: it comes with this lot. Do not show it.
    Later(u8),
}

/// The field of [`Settings`] that a setting changes.
macro_rules! field {
    ($($field:ident).+) => {
        crate::settings::list::Field::Ready {
            get: |settings| crate::settings::Stored::write(&settings.$($field).+),
            set: |settings, value| match crate::settings::Stored::read(value) {
                Some(value) => {
                    settings.$($field).+ = value;
                    true
                }
                None => false,
            },
        }
    };
}
use field;

const fn setting(name: &'static str, title: &'static str, control: Control) -> Setting {
    Setting {
        name,
        title,
        description: "",
        words: "",
        feature: "",
        control,
        checked: Checked::Guess,
        field: Field::Later(4),
        applies: |_| true,
    }
}

const fn switch(name: &'static str, title: &'static str) -> Setting {
    setting(name, title, Control::Switch)
}

const fn choices(name: &'static str, title: &'static str, all: &'static [Choice]) -> Setting {
    setting(name, title, Control::Choices(all))
}

const fn number(name: &'static str, title: &'static str, range: Range) -> Setting {
    setting(name, title, Control::Number(range))
}

const fn range(min: f64, max: f64, step: f64, unit: &'static str) -> Range {
    Range {
        min,
        max,
        step,
        unit,
    }
}

impl Setting {
    const fn about(mut self, description: &'static str) -> Self {
        self.description = description;
        self
    }

    const fn words(mut self, words: &'static str) -> Self {
        self.words = words;
        self
    }

    const fn feature(mut self, feature: &'static str) -> Self {
        self.feature = feature;
        self
    }

    const fn checked(mut self, by: &'static str) -> Self {
        self.checked = Checked::By(by);
        self
    }

    const fn ready(mut self, field: Field) -> Self {
        self.field = field;
        self
    }

    const fn only_if(mut self, applies: fn(&Settings) -> bool) -> Self {
        self.applies = applies;
        self
    }

    const fn later(mut self, lot: u8) -> Self {
        self.field = Field::Later(lot);
        self
    }

    /// Whether it does something now. The others must not be shown.
    pub fn is_ready(&self) -> bool {
        matches!(self.field, Field::Ready { .. })
    }

    pub fn default(&self) -> Option<Value> {
        self.value(&Settings::default())
    }

    /// `None` for a setting that comes later.
    pub fn value(&self, settings: &Settings) -> Option<Value> {
        match self.field {
            Field::Ready { get, .. } => Some(get(settings)),
            Field::Later(_) => None,
        }
    }

    /// Whether the user has chosen something else than the default.
    pub fn is_changed(&self, settings: &Settings) -> bool {
        self.value(settings) != self.default()
    }

    /// Back to the default value.
    pub fn reset(&self, settings: &mut Settings) {
        if let (Field::Ready { set, .. }, Some(default)) = (self.field, self.default()) {
            set(settings, &default);
        }
    }

    /// The error is a sentence for the user. The settings are then as before.
    pub fn set(&self, settings: &mut Settings, value: &Value) -> Result<(), String> {
        let Field::Ready { set, .. } = self.field else {
            return Err(format!("dinorex does not have \"{}\" yet.", self.name));
        };
        if self.takes(value) && set(settings, value) {
            return Ok(());
        }
        let wanted = self.control.wanted();
        Err(format!("\"{}\" must be {wanted}, not {value}.", self.name))
    }

    fn takes(&self, value: &Value) -> bool {
        let within = |min: f64, max: f64| {
            let number = value.as_f64();
            number.is_some_and(|number| (min..=max).contains(&number))
        };
        match self.control {
            Control::Number(range) => within(range.min, range.max),
            Control::Share => within(0., 1.),
            Control::Theme { .. } => !value.as_str().is_none_or(str::is_empty),
            _ => true,
        }
    }

    /// Whether the search finds it. Every word must be somewhere, the title of its section
    /// included.
    pub fn matches(&self, search: &str) -> bool {
        let section = section_of(self).map_or("", |section| section.title);
        let text = [self.title, self.description, self.words, section];
        let text = text.join(" ").to_lowercase();
        let search = search.to_lowercase();
        search.split_whitespace().all(|word| text.contains(word))
    }
}

impl Control {
    fn wanted(&self) -> String {
        match self {
            Self::Switch => "true or false".to_owned(),
            Self::Choices(choices) | Self::Colors(choices) => {
                let names: Vec<_> = choices.iter().map(|choice| choice.name).collect();
                format!("one of {}", names.join(", "))
            }
            Self::Number(range) => format!("a number from {} to {}", range.min, range.max),
            Self::Share => "a number from 0 to 1".to_owned(),
            Self::Text => "a text".to_owned(),
            Self::Host => "the name of a host".to_owned(),
            Self::Folder => "the path of a folder".to_owned(),
            Self::Shell => "a command".to_owned(),
            Self::Font => "the name of a font".to_owned(),
            Self::FontStyle => "the name of a style, such as Light".to_owned(),
            Self::Fonts => "names of fonts with commas".to_owned(),
            Self::Words => "words with commas".to_owned(),
            Self::Origins => "web origins with commas".to_owned(),
            Self::Buttons(_) => "names of buttons with commas".to_owned(),
            Self::Theme { .. } => "the name of a theme".to_owned(),
        }
    }
}

/// In the order of the pages.
pub fn sections() -> impl Iterator<Item = &'static Section> {
    let groups = [
        other::SECTIONS,
        interface::SECTIONS,
        tabs_and_panes::SECTIONS,
        themes::SECTIONS,
        terminal::SECTIONS,
    ];
    let on = move |page: Page| {
        let all = groups.into_iter().flatten();
        all.filter(move |section| section.page == page)
    };
    Page::all().flat_map(on)
}

/// The settings of a page that work.
pub fn settings_of(page: Page) -> impl Iterator<Item = &'static Setting> {
    let on_page = sections().filter(move |section| section.page == page);
    let settings = on_page.flat_map(|section| section.settings);
    settings.filter(|setting| setting.is_ready())
}

/// Where a setting is.
pub fn section_of(setting: &Setting) -> Option<&'static Section> {
    let is_in = |section: &&Section| section.settings.iter().any(|it| it.name == setting.name);
    sections().find(is_in)
}

pub fn settings() -> impl Iterator<Item = &'static Setting> {
    sections().flat_map(|section| section.settings)
}

pub fn find(name: &str) -> Option<&'static Setting> {
    settings().find(|setting| setting.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::ShownWhen;
    use serde_json::json;
    use std::collections::HashSet;

    #[test]
    fn a_name_is_there_once() {
        let mut names = HashSet::new();
        for setting in settings() {
            assert!(
                names.insert(setting.name),
                "{} is there twice",
                setting.name
            );
        }
    }

    /// Reading back what was written gives the same, and the default is one of the answers.
    #[test]
    fn every_default_is_a_good_value() {
        for setting in settings().filter(|setting| setting.is_ready()) {
            let default = setting.default().unwrap();
            let mut settings = Settings::default();
            assert_eq!(setting.set(&mut settings, &default), Ok(()));
            assert_eq!(settings, Settings::default(), "{}", setting.name);
        }
    }

    #[test]
    fn the_tabs_of_the_quick_terminal_were_a_switch() {
        let setting = find("quick_terminal.toolbar").unwrap();
        let mut settings = Settings::default();
        for (value, shown) in [
            (json!(false), ShownWhen::Hidden),
            (json!("on_hover"), ShownWhen::OnHover),
            (json!(true), ShownWhen::Always),
        ] {
            assert_eq!(setting.set(&mut settings, &value), Ok(()));
            assert_eq!(settings.quick_terminal.toolbar, shown);
        }
    }

    #[test]
    fn a_wrong_value_is_told_and_changes_nothing() {
        let mut settings = Settings::default();
        let mut set = |name: &str, value| find(name).unwrap().set(&mut settings, &value);
        let error = set("interface.panes.density", json!("huge")).unwrap_err();
        assert!(error.contains("comfortable, compact"), "{error}");
        assert!(set("interface.panes.density", json!(3)).is_err());
        assert!(set("terminal.typography.size", json!(1000)).is_err());
        assert!(set("interface.inactive_panes.content_opacity", json!(70)).is_err());
        assert!(set("themes.dark.palette", json!("")).is_err());
        let later = set("developer.mode.enabled", json!(true)).unwrap_err();
        assert!(later.contains("yet"), "{later}");
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn the_search_takes_words_in_any_order() {
        let density = find("interface.panes.density").unwrap();
        assert!(density.matches("compact pane"));
        assert!(!density.matches("compact font"));
        let inactive = find("interface.inactive_panes.content_opacity").unwrap();
        assert!(inactive.matches("inactive opacity"));
    }

    /// Entries of the Mac app without a line here, and why.
    const NOT_HERE: &[(&str, &str)] = &[
        ("app-icon-", "their icon"),
        ("app-version-", "the package manager updates the app"),
        ("keyboard-option-key", "a key of macOS"),
        ("cursor-cursor-shaders", "off is a choice of the trail"),
        ("colors-use-display-p3", "the drawing is in sRGB"),
        (
            "experimental-features-terminal-anchoring",
            "text starts at the top",
        ),
        ("resizing-smooth", "the server answers within a frame"),
        (
            "advanced-font-settings-font-smoothing",
            "text over a transparent window has one kind of edges",
        ),
        ("window-preserve-width", "the compositor sizes the window"),
        (
            "override-window-appearance-background-",
            "the compositor blurs",
        ),
        (
            "override-window-appearance-use-system",
            "a material of macOS",
        ),
        ("quick-terminal-shortcut", "the desktop has its shortcuts"),
        ("advanced-customization-", "opens a page"),
        (
            "experimental-features-advanced-appearance",
            "transparency is always there",
        ),
        ("coding-agents-", "a list of agents"),
        ("agent-behavior-", "each agent keeps it"),
        ("rex-server-", "a state"),
        ("server-version-", "a state"),
        ("local-api-", "a state"),
        ("tailscale-", "the server has it"),
        ("web-client-origins-", "the server has it"),
        ("pair", "a list of devices"),
        ("install-rex-", "opens a page"),
        ("ssh-ssh-agent-status", "a state"),
        ("experimental-features-connect-through", "the server has it"),
        (
            "experimental-features-use-superlogical",
            "the server has it",
        ),
    ];

    #[test]
    fn every_setting_of_the_mac_app_is_here_or_has_a_reason() {
        let triage = concat!(env!("CARGO_MANIFEST_DIR"), "/../../features/triage.json");
        let triage: Value = serde_json::from_slice(&std::fs::read(triage).unwrap()).unwrap();
        let entries = triage.as_object().unwrap().keys();
        let known: HashSet<&str> = entries
            .filter_map(|id| id.strip_prefix("setting:setting-"))
            .collect();
        let here: HashSet<&str> = settings().map(|setting| setting.feature).collect();
        for feature in here.iter().filter(|feature| !feature.is_empty()) {
            assert!(known.contains(feature), "{feature} is not an entry");
        }
        for feature in known.difference(&here) {
            let mut reasons = NOT_HERE.iter();
            let has_reason = reasons.any(|(start, _)| feature.starts_with(start));
            assert!(has_reason, "{feature} has no line");
        }
    }
}
