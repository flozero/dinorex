//! The control of each setting, whatever page or search shows it.

use super::pickers::{folder_button, font_menu, host_menu, shell_menu};
use dinorex_term_view::styles;
use dinorex_ui::controls::{
    NumberChanged, NumberField, TextChanged, TextLine, menu_button, segmented, slider, swatches,
    switch,
};
use dinorex_ui::settings::list::{Control, Range, Setting};
use dinorex_ui::{
    Choice, Fonts, HighlightColor, Icon, Settings, Theme, Themes, Tooltip, cancel_preview,
    change_setting, icon_button, listed, preview_settings, toggle_listed, try_theme,
};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, IntoElement, ParentElement, SharedString, Styled,
    Subscription, Window, div, px,
};
use serde_json::Value;
use std::collections::HashMap;

/// Choices that take more letters than this do not fit side by side.
const MOST_LETTERS: usize = 22;

/// The fields where the user types. They live as long as the screen.
#[derive(Default)]
pub struct Fields {
    numbers: HashMap<&'static str, (Entity<NumberField>, Subscription)>,
    texts: HashMap<&'static str, (Entity<TextLine>, Subscription)>,
}

/// A wrong value cannot come from a control.
pub fn change(setting: &Setting, value: impl Into<Value>, cx: &mut App) {
    if let Err(problem) = change_setting(setting.name, value.into(), cx) {
        eprintln!("dinorex: {problem}");
    }
}

/// The setting that has the theme for light or for dark.
pub fn theme_setting(dark: bool) -> &'static str {
    match dark {
        true => "themes.dark.palette",
        false => "themes.light.palette",
    }
}

/// Shows a value while the user looks at a list. `None`: they chose nothing.
pub fn try_value(setting: &'static Setting, value: Option<Value>, cx: &mut App) {
    match (value, setting.control) {
        (None, _) => cancel_preview(cx),
        (Some(Value::String(name)), Control::Theme { dark }) => try_theme(&name, dark, cx),
        (Some(value), _) => preview_settings(cx, |settings| {
            // What a list offers can be set.
            let _ = setting.set(settings, &value);
        }),
    }
}

/// The names that a font or a theme can have.
pub fn names(setting: &Setting, cx: &App) -> Vec<SharedString> {
    match setting.control {
        Control::Theme { dark } => {
            let themes = Themes::get(cx).iter();
            let themes = themes.filter(|theme| theme.is_dark() == dark);
            themes.map(|theme| theme.name.clone()).collect()
        }
        Control::Font => {
            // The first line goes back to the font that comes with dinorex, or to no font.
            let default = setting.default().unwrap_or_default();
            let default = SharedString::from(default.as_str().unwrap_or_default().to_owned());
            let fonts = Fonts::names(cx);
            let others = fonts.iter().filter(|name| **name != default).cloned();
            std::iter::once(default.clone()).chain(others).collect()
        }
        Control::FontStyle => {
            let styles = styles(Settings::get(cx), cx.text_system());
            let styles = styles.into_iter().map(SharedString::from);
            std::iter::once(SharedString::default())
                .chain(styles)
                .collect()
        }
        _ => Vec::new(),
    }
}

fn beside(helper: impl IntoElement, field: Entity<TextLine>) -> AnyElement {
    let both = div().flex().items_center().gap(px(8.));
    both.child(helper).child(field).into_any_element()
}

impl Fields {
    pub fn control<V: 'static>(
        &mut self,
        setting: &'static Setting,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> AnyElement {
        let value = setting.value(Settings::get(cx)).unwrap_or_default();
        match setting.control {
            Control::Switch => switch(setting.name, value == true)
                .name(setting.title)
                .on_change(|on, _, cx| change(setting, on, cx))
                .into_any_element(),
            Control::Choices(choices) => choice(setting, choices, &value),
            Control::Colors(choices) => {
                let theme = Theme::get(cx);
                let colors = HighlightColor::ALL.iter().zip(choices);
                let colors = colors.map(|(color, choice)| (choice.label, color.color(theme)));
                swatches(setting.name, colors, place(choices, &value).unwrap_or(0))
                    .on_change(|index, _, cx| change(setting, choices[index].name, cx))
                    .into_any_element()
            }
            Control::Share => {
                let share = value.as_f64().unwrap_or_default() as f32;
                slider(setting.name, share, 0. ..=1., 0.01)
                    .name(setting.title)
                    .on_change(|share, _, cx| change(setting, dinorex_ui::number(share.into()), cx))
                    .into_any_element()
            }
            Control::Number(range) => self
                .number(setting, range, &value, window, cx)
                .into_any_element(),
            Control::Text => self.text(setting, &value, window, cx).into_any_element(),
            Control::Host => {
                host_menu(setting, value.as_str().unwrap_or_default(), cx).into_any_element()
            }
            Control::Folder => beside(
                folder_button(setting),
                self.text(setting, &value, window, cx),
            ),
            Control::Shell => beside(
                shell_menu(setting, value.as_str().unwrap_or_default()),
                self.text(setting, &value, window, cx),
            ),
            Control::Words | Control::Origins => div().into_any_element(),
            Control::Buttons(choices) => buttons(setting, choices, &value),
            Control::Fonts => font_menu(setting, cx).into_any_element(),
            Control::Font | Control::FontStyle | Control::Theme { .. } => list(setting, &value, cx),
        }
    }

    fn number<V: 'static>(
        &mut self,
        setting: &'static Setting,
        range: Range,
        value: &Value,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Entity<NumberField> {
        let value = value.as_f64().unwrap_or_default();
        let (field, _) = self.numbers.entry(setting.name).or_insert_with(|| {
            let field = cx.new(|cx| NumberField::new(value, range, window, cx));
            let changes = cx.subscribe(&field, |_, _, NumberChanged(value), cx| {
                change(setting, dinorex_ui::number(*value), cx)
            });
            (field, changes)
        });
        field.update(cx, |field, cx| field.set_value(value, window, cx));
        field.clone()
    }

    fn text<V: 'static>(
        &mut self,
        setting: &'static Setting,
        value: &Value,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Entity<TextLine> {
        let value = value.as_str().unwrap_or_default().to_owned();
        let (field, _) = self.texts.entry(setting.name).or_insert_with(|| {
            let field = cx.new(|cx| TextLine::new(value.clone(), "None", px(190.), window, cx));
            let changes = cx.subscribe(&field, |_, _, TextChanged(text), cx| {
                change(setting, text.as_str(), cx)
            });
            (field, changes)
        });
        field.update(cx, |field, cx| field.set_value(&value, window, cx));
        field.clone()
    }
}

/// The buttons as they are in the window. A click hides one, or shows it again.
fn buttons(setting: &'static Setting, choices: &'static [Choice], value: &Value) -> AnyElement {
    let hidden = value.as_str().unwrap_or_default().to_owned();
    let buttons = choices.iter().map(|choice| {
        let is_shown = listed(&hidden).all(|name| name != choice.name);
        let toggled = toggle_listed(&hidden, choice.name);
        let tooltip = Tooltip::new(match is_shown {
            true => format!("Hide {}", choice.label),
            false => format!("Show {}", choice.label),
        });
        icon_button(choice.name, button_icon(choice.name))
            .page()
            .active(is_shown)
            .tooltip(tooltip)
            .on_click(move |_, _, cx| change(setting, toggled.as_str(), cx))
    });
    let row = div().flex().gap(px(4.)).children(buttons);
    row.into_any_element()
}

fn button_icon(name: &str) -> Icon {
    match name {
        "activity" => Icon::Activity,
        "palette" => Icon::Command,
        "new_tab" => Icon::Plus,
        "split_right" => Icon::SplitRight,
        "split_down" => Icon::SplitDown,
        "float" => Icon::Float,
        "zoom" => Icon::Zoom,
        _ => Icon::Close,
    }
}

fn place(choices: &[Choice], value: &Value) -> Option<usize> {
    choices.iter().position(|choice| *value == choice.name)
}

/// Few short choices are side by side, the others in a menu.
fn choice(setting: &'static Setting, choices: &'static [Choice], value: &Value) -> AnyElement {
    let selected = place(choices, value);
    let labels = choices.iter().map(|choice| choice.label);
    let letters: usize = labels.clone().map(str::len).sum();
    let choose = |index: usize, _: &mut Window, cx: &mut App| {
        change(setting, choices[index].name, cx);
    };
    match selected {
        Some(selected) if choices.len() <= 3 && letters <= MOST_LETTERS => {
            segmented(setting.name, labels, selected)
                .on_change(choose)
                .into_any_element()
        }
        _ => menu_button(setting.name, labels, selected)
            .on_change(choose)
            .into_any_element(),
    }
}

/// Fonts and themes, tried as the user goes over them.
fn list(setting: &'static Setting, value: &Value, cx: &App) -> AnyElement {
    let names = names(setting, cx);
    let selected = names.iter().position(|name| *value == name.as_ref());
    let labels = names.iter().map(|name| match name.is_empty() {
        true => SharedString::from("Automatic"),
        false => name.clone(),
    });
    let labels: Vec<_> = labels.collect();
    let tried = names.clone();
    // A theme that is gone, or a font of another machine.
    let shown = value.as_str().unwrap_or_default().to_owned();
    menu_button(setting.name, labels, selected)
        .shown(shown)
        .on_change(move |index, _, cx| change(setting, names[index].as_ref(), cx))
        .on_try(move |index, _, cx| {
            let value = index.map(|index| tried[index].as_ref().into());
            try_value(setting, value, cx)
        })
        .into_any_element()
}
