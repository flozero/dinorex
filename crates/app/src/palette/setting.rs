//! A setting in the palette: its choices, tried as the user goes over them, or a value to type.

use super::{Choice, Content, Then};
use crate::settings::{change, hosts_to_choose, names, try_value};
use crate::workspace::Workspace;
use dinorex_ui::picker::{Item, Mode, Page, Section};
use dinorex_ui::settings::list::{Control, Setting};
use dinorex_ui::{Fonts, Settings, cancel_preview, change_setting, load_fonts, number};
use gpui::{App, Context, SharedString};
use serde_json::Value;

pub struct SettingPage {
    setting: &'static Setting,
    /// The value before anything was tried.
    before: Value,
}

impl SettingPage {
    /// `None` for a switch: it has nothing to choose.
    pub fn of(setting: &'static Setting, cx: &mut App) -> Option<Self> {
        if setting.control == Control::Switch {
            return None;
        }
        if setting.control == Control::Font && Fonts::names(cx).is_empty() {
            load_fonts(cx);
        }
        Some(Self {
            setting,
            before: setting.value(Settings::get(cx)).unwrap_or_default(),
        })
    }

    /// The names of the values, and what people read.
    fn choices(&self, cx: &App) -> Vec<(SharedString, SharedString)> {
        match self.setting.control {
            Control::Choices(choices) | Control::Colors(choices) => {
                let choices = choices.iter();
                let choices = choices.map(|choice| (choice.name.into(), choice.label.into()));
                choices.collect()
            }
            Control::Host => hosts_to_choose(cx),
            Control::Font | Control::FontStyle | Control::Theme { .. } => {
                let shown = |name: SharedString| match name.is_empty() {
                    true => (name, "Automatic".into()),
                    false => (name.clone(), name),
                };
                names(self.setting, cx).into_iter().map(shown).collect()
            }
            _ => Vec::new(),
        }
    }

    /// A percentage is typed as `15` or `15%`.
    fn read(&self, text: &str) -> Option<Value> {
        let is_share = match self.setting.control {
            Control::Number(range) => range.unit == "%",
            Control::Share => true,
            _ => return Some(text.trim().into()),
        };
        let text = text
            .trim()
            .trim_end_matches(|letter: char| !letter.is_ascii_digit());
        let value: f64 = text.replace(',', ".").parse().ok()?;
        Some(number(if is_share { value / 100. } else { value }))
    }

    fn written(&self) -> String {
        match (self.setting.control, self.before.as_f64()) {
            (Control::Share, Some(value)) => format!("{}%", (value * 100.).round()),
            (Control::Number(range), Some(value)) => match range.unit {
                "%" => format!("{}%", (value * 100.).round()),
                unit => format!("{value} {unit}").trim().to_owned(),
            },
            _ => self.before.as_str().unwrap_or_default().to_owned(),
        }
    }
}

impl Content for SettingPage {
    fn page(&self, _: &Workspace, cx: &App) -> Page {
        let items = self.choices(cx).into_iter().map(|(name, label)| {
            let is_now = self.before == name.as_ref();
            Item::new(name, label).checked(is_now)
        });
        let items: Vec<_> = items.collect();
        let has_choices = !items.is_empty();
        let id = format!("setting:{}", self.setting.name);
        let mut page =
            Page::new(id, self.setting.title, vec![Section::new(items)]).titled(self.setting.title);
        page.starts_on_checked = has_choices;
        page.previews = has_choices;
        if !has_choices {
            page.text = self.written().into();
            return page.mode(Mode::Text {
                confirm: "Set".into(),
            });
        }
        page
    }

    fn preview(&mut self, item: &str, cx: &mut Context<Workspace>) {
        try_value(self.setting, Some(item.into()), cx);
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        cancel_preview(cx);
        match choice {
            Choice::Item(name) => change(self.setting, name.as_ref(), cx),
            Choice::Text(text) => {
                let Some(value) = self.read(&text) else {
                    return Then::Refuse("It must be a number.".into());
                };
                if let Err(why) = change_setting(self.setting.name, value, cx) {
                    return Then::Refuse(why.into());
                }
            }
            _ => return Then::Stay,
        }
        Then::close()
    }

    fn cancel(&mut self, cx: &mut Context<Workspace>) {
        cancel_preview(cx);
    }
}
