//! The questions a terminal asks, in a small card over it.

use dinorex_term::Target;
use dinorex_ui::{CALM, Elevation, Settings, TextRole, Theme, Typography, popup, update_settings};
use gpui::{
    AnyElement, App, Context, Div, Hsla, IntoElement, KeyDownEvent, MouseButton, SharedString,
    Stateful, Window, div, prelude::*, px,
};
use std::time::Instant;

use crate::clipboard_read::Request;
use crate::fonts;
use crate::links::target_text;
use crate::view::{TerminalEvent, TerminalView};

pub enum Prompt {
    /// This text could run commands.
    Paste(String),
    /// This link is not the one that the text shows.
    Link(Target),
    /// This link opens another app. Its scheme is the second one.
    App(Target, String),
    /// Opening this file could run it.
    Program(Target),
    /// A program asks for the text of the clipboard.
    ReadClipboard(Request),
}

/// The question on screen.
pub struct Question {
    prompt: Prompt,
    asked: Instant,
}

/// How much of a paste the card shows.
const LINES_SHOWN: usize = 6;

impl Prompt {
    fn title(&self) -> &'static str {
        match self {
            Prompt::Paste(_) => "This paste could run commands",
            Prompt::Link(_) => "This link goes somewhere else",
            Prompt::App(..) => "This link opens another app",
            Prompt::Program(_) => "This file could run commands",
            Prompt::ReadClipboard(_) => "Let this program read the clipboard?",
        }
    }

    fn accept(&self) -> &'static str {
        match self {
            Prompt::Paste(_) => "Paste",
            Prompt::Link(_) | Prompt::App(..) => "Open",
            Prompt::Program(_) => "Open Anyway",
            Prompt::ReadClipboard(_) => "Allow",
        }
    }

    /// The text itself, or its start.
    fn details(&self) -> Vec<SharedString> {
        let text = match self {
            Prompt::Paste(text) => text.replace('\r', "\n"),
            Prompt::Link(target) | Prompt::Program(target) | Prompt::App(target, _) => {
                return target_details(target);
            }
            Prompt::ReadClipboard(request) => {
                return request.program().map(Into::into).into_iter().collect();
            }
        };
        let mut shown = Vec::new();
        for line in text.lines().take(LINES_SHOWN) {
            shown.push(visible(line));
        }
        let more = text.lines().count().saturating_sub(LINES_SHOWN);
        if more > 0 {
            shown.push(format!("… {more} more").into());
        }
        shown
    }
}

/// A file has its name first: the end of a long line is cut.
fn target_details(target: &Target) -> Vec<SharedString> {
    if let Target::File { path, .. } = target
        && let (Some(name), Some(folder)) = (path.file_name(), path.parent())
    {
        let (name, folder) = (name.to_string_lossy(), folder.to_string_lossy());
        return vec![visible(&name), visible(&folder)];
    }
    vec![visible(&target_text(target))]
}

/// Without the characters that hide or move the ones around them.
fn visible(line: &str) -> SharedString {
    let hides = |character: char| {
        let turns = matches!(character, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
        character.is_control() || turns
    };
    line.replace(hides, " ").into()
}

impl TerminalView {
    /// Asks the user. The caller waits if there is a question already: the answer to that one must
    /// not go to this one.
    pub(crate) fn ask(&mut self, prompt: Prompt, cx: &mut Context<Self>) {
        self.question = Some(Question {
            prompt,
            asked: Instant::now(),
        });
        cx.notify();
    }

    /// While a question is there, keys only answer it.
    pub(crate) fn prompt_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(question) = &self.question else {
            return;
        };
        if event.is_held {
            // It may be down since before the question.
            return;
        }
        let last = question.asked.max(self.last_key.unwrap_or(question.asked));
        match event.keystroke.key.as_str() {
            "enter" if last.elapsed() > CALM => self.accept_prompt(cx),
            "escape" => self.cancel_prompt(cx),
            _ => {}
        }
    }

    fn accept_prompt(&mut self, cx: &mut Context<Self>) {
        match self.question.take().map(|question| question.prompt) {
            // What was typed since the paste still waits behind it.
            Some(Prompt::Paste(text)) => self.paste_now(text, cx),
            Some(Prompt::Link(target) | Prompt::Program(target) | Prompt::App(target, _)) => {
                cx.emit(TerminalEvent::Open(target))
            }
            Some(Prompt::ReadClipboard(request)) => self.give_clipboard(request, cx),
            None => {}
        }
        self.go_on(cx);
        cx.notify();
    }

    /// The answer is also for the next links of this kind.
    pub(crate) fn always_accept(&mut self, cx: &mut Context<Self>) {
        if let Some(Prompt::App(_, scheme)) = self.question.as_ref().map(|asked| &asked.prompt) {
            let scheme = scheme.clone();
            update_settings(cx, |settings| {
                let trusted = &settings.trusted_links;
                settings.trusted_links = match trusted.is_empty() {
                    true => scheme.clone().into(),
                    false => format!("{trusted}, {scheme}").into(),
                };
            });
        }
        self.accept_prompt(cx);
    }

    fn cancel_prompt(&mut self, cx: &mut Context<Self>) {
        self.question = None;
        self.go_on(cx);
        cx.notify();
    }

    pub(crate) fn render_prompt(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let prompt = &self.question.as_ref()?.prompt;
        let theme = Theme::get(cx);
        let (text, danger) = (theme.surfaces.text, theme.palette.danger);
        let cancel = button("cancel", "Cancel", text)
            .on_click(cx.listener(|view, _, _, cx| view.cancel_prompt(cx)));
        let accept = button("accept", prompt.accept(), danger)
            .on_click(cx.listener(|view, _, _, cx| view.accept_prompt(cx)));
        let always = matches!(prompt, Prompt::App(..)).then(|| {
            button("always", "Always Open", text)
                .on_click(cx.listener(|view, _, _, cx| view.always_accept(cx)))
        });
        let buttons = [Some(cancel), always, Some(accept)];
        let buttons = buttons.into_iter().flatten().collect();
        let card = card(prompt.title(), prompt.details(), buttons, window, cx);
        let layer = div()
            .absolute()
            .inset_0()
            .p(px(12.0))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card);
        Some(layer.into_any_element())
    }
}

/// What a terminal has to say, over it.
pub fn card(
    title: &'static str,
    details: Vec<SharedString>,
    buttons: Vec<Stateful<Div>>,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = Theme::get(cx);
    let title = div()
        .text_role(TextRole::SessionName)
        .text_center()
        .child(title);
    let has_details = !details.is_empty();
    let details = details.into_iter().map(|line| {
        let line = if line.is_empty() { " ".into() } else { line };
        div().truncate().child(line)
    });
    let details = div()
        .p(px(8.0))
        .rounded(px(8.0))
        .bg(theme.surfaces.popup_field)
        .text_color(theme.surfaces.text_secondary)
        .text_role(TextRole::Caption)
        .font_family(fonts::family(Settings::get(cx), cx.text_system()))
        .children(details);
    popup(Elevation::Popup, window, cx)
        .occlude()
        .w(px(300.0))
        .max_w_full()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(title)
        .when(has_details, |card| card.child(details))
        .child(div().flex().gap(px(8.0)).children(buttons))
}

pub fn button(id: &'static str, label: &'static str, color: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .h(px(24.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(color.opacity(0.12))
        .hover(move |style| style.bg(color.opacity(0.2)))
        .text_color(color)
        .text_role(TextRole::PaneTitle)
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_paste_shows_its_start() {
        let text: String = (1..=10).map(|line| format!("line {line}\n")).collect();
        let details = Prompt::Paste(text).details();
        assert_eq!(details.len(), 7);
        assert_eq!(details[0], "line 1");
        assert_eq!(details[6], "… 4 more");
    }

    #[test]
    fn the_name_of_a_file_is_not_cut() {
        let target = Target::File {
            path: "/a/long/folder/run.sh".into(),
            line: None,
            column: None,
        };
        let details = Prompt::Program(target).details();
        assert_eq!(details, ["run.sh", "/a/long/folder"]);
    }

    #[test]
    fn hidden_characters_do_not_reach_the_card() {
        let details = Prompt::Paste("a\x1bb\u{202E}\rc".into()).details();
        assert_eq!(details, ["a b ", "c"]);
    }
}
