//! What helps to fill a text: the shells of the machine, a dialog for a folder, and fonts in order.

use super::controls::change;
use crate::hosts::{self, HERE, Host};
use dinorex_ui::controls::{button, menu_button};
use dinorex_ui::settings::list::{Control, Setting};
use dinorex_ui::{Fonts, Icon, PillKind, Settings, TextRole, Theme, Typography};
use gpui::{
    AnyElement, App, AppContext, Context, Div, IntoElement, KeyDownEvent, ParentElement,
    PathPromptOptions, Render, SharedString, Stateful, Styled, Window, div, prelude::*, px,
};
use std::path::Path;

/// In a list of shells, but not to work in.
const NOT_SHELLS: [&str; 5] = [
    "sh",
    "rbash",
    "nologin",
    "git-shell",
    "systemd-home-fallback-shell",
];

/// The shells of `/etc/shells`, once each.
fn shells(listed: &str, exists: impl Fn(&Path) -> bool) -> Vec<String> {
    let mut found: Vec<(&str, &str)> = Vec::new();
    for line in listed.lines().map(str::trim) {
        let Some((_, name)) = line.rsplit_once('/').filter(|_| line.starts_with('/')) else {
            continue;
        };
        let is_new = found.iter().all(|(_, other)| *other != name);
        if is_new && !NOT_SHELLS.contains(&name) && exists(Path::new(line)) {
            found.push((line, name));
        }
    }
    found.into_iter().map(|(path, _)| path.to_owned()).collect()
}

pub fn shell_menu(setting: &'static Setting, value: &str) -> impl IntoElement {
    let listed = std::fs::read_to_string("/etc/shells").unwrap_or_default();
    let mut paths = shells(&listed, Path::exists);
    let names = paths.iter().map(|path| {
        let name = path.rsplit('/').next().unwrap_or_default();
        SharedString::from(name.to_owned())
    });
    let mut names: Vec<_> = names.collect();
    names.insert(0, "Your shell".into());
    paths.insert(0, String::new());
    let selected = paths.iter().position(|path| path == value);
    menu_button("shells", names, selected)
        .shown("Other")
        .on_change(move |index, _, cx| change(setting, paths[index].as_str(), cx))
}

/// The hosts of a setting: what it keeps, and what people read. An id stays when the name changes.
pub fn hosts_to_choose(cx: &App) -> Vec<(SharedString, SharedString)> {
    let kept = |host: &Host| match host.is_here() {
        true => SharedString::default(),
        false => host.id.clone(),
    };
    let hosts = hosts::list(cx).iter();
    hosts.map(|host| (kept(host), host.name())).collect()
}

pub fn host_menu(setting: &'static Setting, value: &str, cx: &App) -> impl IntoElement {
    let choices = hosts_to_choose(cx);
    let names: Vec<_> = choices.iter().map(|(_, name)| name.clone()).collect();
    let chosen = match value.trim() {
        "" => Some(HERE),
        value => hosts::named(value, cx).map(|host| host.id.clone()),
    };
    let selected = hosts::list(cx)
        .iter()
        .position(|host| Some(&host.id) == chosen.as_ref());
    // The host has been removed, or its name in the file is wrong.
    menu_button(setting.name, names, selected)
        .shown("No such host")
        .on_change(move |index, _, cx| change(setting, choices[index].0.as_ref(), cx))
}

pub fn folder_button(setting: &'static Setting) -> impl IntoElement {
    button("choose-folder", "Choose…", PillKind::Quiet).on_click(move |_, _, cx| {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |cx| match chosen.await {
            Ok(Ok(Some(folders))) => cx.update(|cx| {
                if let Some(folder) = folders.first() {
                    change(setting, folder.display().to_string(), cx);
                }
            }),
            Ok(Err(error)) => eprintln!("dinorex: the folder dialog does not open: {error}"),
            // Cancelled, or the app is closing.
            _ => {}
        })
        .detach();
    })
}

fn split(value: &str) -> Vec<SharedString> {
    let names = value.split(',').map(str::trim);
    let mut fonts: Vec<SharedString> = Vec::new();
    for name in names.filter(|name| !name.is_empty()) {
        // The second one would never be used.
        if fonts.iter().all(|font| font != name) {
            fonts.push(name.to_owned().into());
        }
    }
    fonts
}

pub fn chosen(setting: &Setting, cx: &App) -> Vec<SharedString> {
    let value = setting.value(Settings::get(cx)).unwrap_or_default();
    split(value.as_str().unwrap_or_default())
}

fn moved(mut names: Vec<SharedString>, from: usize, to: usize) -> Vec<SharedString> {
    if from < names.len() && to < names.len() {
        let name = names.remove(from);
        names.insert(to, name);
    }
    names
}

pub fn save(setting: &'static Setting, names: &[SharedString], cx: &mut App) {
    change(setting, names.join(", "), cx);
}

/// Adds a font at the end of the list.
pub fn font_menu(setting: &'static Setting, cx: &App) -> impl IntoElement {
    let now = chosen(setting, cx);
    let fonts = Fonts::fallbacks(cx);
    let others = fonts.iter().filter(|name| !now.contains(name)).cloned();
    let others: Vec<_> = others.collect();
    menu_button(setting.name, others.clone(), None)
        .shown("Add a font")
        .on_change(move |index, _, cx| {
            let mut names = chosen(setting, cx);
            names.push(others[index].clone());
            save(setting, &names, cx);
        })
}

/// A font of the list that the user drags.
struct FontPlace(usize);

/// What follows the pointer.
struct Dragged {
    name: SharedString,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        div()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .bg(theme.palette.accent_solid)
            .text_color(theme.palette.accent_on_solid)
            .text_role(TextRole::Row)
            .child(self.name.clone())
    }
}

/// The names of the list. Fonts have an order: they are dragged up and down, and Alt and the arrows
/// move one too.
pub fn rows(setting: &'static Setting, cx: &App) -> Option<AnyElement> {
    let names = chosen(setting, cx);
    if names.is_empty() {
        return None;
    }
    let rows = names.iter().enumerate();
    let rows = rows.map(|(index, name)| {
        let row = row(setting, index, name.clone(), cx);
        match setting.control {
            Control::Fonts => font_row(row, setting, index, name.clone(), cx),
            _ => row,
        }
    });
    let list = div().flex().flex_col().gap(px(2.)).children(rows);
    Some(list.into_any_element())
}

/// A name with the button that removes it.
fn row(setting: &'static Setting, index: usize, name: SharedString, cx: &App) -> Stateful<Div> {
    let theme = Theme::get(cx);
    let (accent, quiet) = (theme.palette.accent_solid, theme.surfaces.text_secondary);
    let remove = move |cx: &mut App| {
        let mut names = chosen(setting, cx);
        if index < names.len() {
            names.remove(index);
        }
        save(setting, &names, cx);
    };
    let close = div()
        .id("remove")
        .p(px(3.))
        .rounded(px(8.))
        .hover(|button| button.bg(theme.surfaces.button_hover))
        .on_click(move |_, _, cx| remove(cx))
        .child(Icon::Close.view(px(11.)).text_color(quiet));
    let is_font = setting.control == Control::Fonts;
    let grip = is_font.then(|| Icon::Move.view(px(12.)).text_color(quiet));
    div()
        // Not its place: the focus follows the font when it moves.
        .id(name.clone())
        .tab_index(0)
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(28.))
        .px(px(8.))
        .rounded(px(7.))
        .bg(theme.surfaces.button_hover.opacity(0.5))
        .text_role(TextRole::Row)
        .focus_visible(|row| row.border_1().border_color(accent))
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            if matches!(event.keystroke.key.as_str(), "delete" | "backspace") {
                remove(cx);
                cx.stop_propagation();
            }
        })
        .children(grip)
        .child(div().flex_1().min_w_0().truncate().child(name))
        .child(close)
}

fn font_row(
    row: Stateful<Div>,
    setting: &'static Setting,
    index: usize,
    name: SharedString,
    cx: &App,
) -> Stateful<Div> {
    let accent = Theme::get(cx).palette.accent_solid;
    let to = move |to: usize, from: usize, cx: &mut App| {
        save(setting, &moved(chosen(setting, cx), from, to), cx);
    };
    row.drag_over::<FontPlace>(move |row, _, _, _| row.bg(accent.opacity(0.35)))
        .on_drag(FontPlace(index), move |_, _, _, cx| {
            let name = name.clone();
            cx.new(|_| Dragged { name })
        })
        .on_drop(move |from: &FontPlace, _, cx| to(index, from.0, cx))
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let key = &event.keystroke;
            match key.key.as_str() {
                "up" if key.modifiers.alt && index > 0 => to(index - 1, index, cx),
                "down" if key.modifiers.alt => to(index + 1, index, cx),
                _ => return,
            }
            cx.stop_propagation();
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_is_there_once_and_only_if_it_exists() {
        let listed = "# shells\n/bin/sh\n/bin/bash\n/usr/bin/bash\n/bin/fish\n/usr/bin/git-shell\n";
        let found = shells(listed, |path| !path.ends_with("fish"));
        assert_eq!(found, ["/bin/bash"]);
    }

    #[test]
    fn a_font_moves_in_its_list() {
        let names = || split("One, Two ,, Three, One");
        assert_eq!(moved(names(), 0, 2), split("Two,Three,One"));
        assert_eq!(moved(names(), 2, 0), split("Three,One,Two"));
        assert_eq!(moved(names(), 2, 3), names());
    }
}
