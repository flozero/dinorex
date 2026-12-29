//! The questions a terminal asks, in a small card over it.

use dinorex_term::{Target, plain};
use dinorex_ui::{CALM, Elevation, Settings, TextRole, Theme, Typography, popup, update_settings};
use gpui::{
    AnyElement, App, Context, Div, Hsla, IntoElement, KeyDownEvent, MouseButton, Pixels,
    SharedString, Stateful, Window, div, font, prelude::*, px,
};
use std::time::Instant;

use crate::clipboard_read::Request;
use crate::fonts;
use crate::links::target_text;
use crate::plain_text::{Room, in_lines, shortened, visible};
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
const LINES_SHOWN_SMALL: usize = 2;
/// How many letters of a text the card shows, the first of these that fits. A longer text says how
/// many are left out.
const MOST_LETTERS: [usize; 4] = [400, 200, 100, 50];
/// What the card takes around the details, with a title on two lines.
const AROUND: Pixels = px(180.);
const WIDTH: Pixels = px(300.);
const PADDING: Pixels = px(12.);
const DETAILS_PADDING: Pixels = px(8.);
/// A program chooses the name: a longer one would hide the button.
const LONGEST_SCHEME: usize = 24;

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

    /// The answer for all the links like this one. It says how many that is.
    fn always(&self) -> Option<SharedString> {
        let Prompt::App(_, scheme) = self else {
            return None;
        };
        let is_short = scheme.len() <= LONGEST_SCHEME;
        is_short.then(|| format!("Always Open All {scheme} Links").into())
    }

    /// The details in lines that fit. `None` when the user could not see what the answer is for.
    fn lines(&self, room: Room) -> Option<Vec<SharedString>> {
        MOST_LETTERS.into_iter().find_map(|most| {
            let lines = in_lines(self.details(most), room.letters);
            (lines.len() <= room.lines).then_some(lines)
        })
    }

    /// The text itself, or its start and its end.
    fn details(&self, most: usize) -> Vec<String> {
        let text = match self {
            Prompt::Paste(text) => text.replace('\r', "\n"),
            Prompt::Link(target) | Prompt::Program(target) | Prompt::App(target, _) => {
                return target_details(target, most);
            }
            Prompt::ReadClipboard(request) => {
                let program = request.program();
                return program
                    .map(|name| visible(&name.to_string()))
                    .into_iter()
                    .collect();
            }
        };
        let mut shown = Vec::new();
        let lines = if most > 100 {
            LINES_SHOWN
        } else {
            LINES_SHOWN_SMALL
        };
        for line in text.lines().take(lines) {
            shown.extend(shortened(&visible(line), most));
        }
        let more = text.lines().count().saturating_sub(lines);
        if more > 0 {
            shown.push(format!("… {more} more"));
        }
        shown
    }
}

/// A file has its name first.
fn target_details(target: &Target, most: usize) -> Vec<String> {
    if let Target::File { path, .. } = target
        && let (Some(name), Some(folder)) = (path.file_name(), path.parent())
    {
        let (name, folder) = (name.to_string_lossy(), folder.to_string_lossy());
        let parts = [&name, &folder].map(|part| shortened(&visible(part), most));
        return parts.concat();
    }
    shortened(&plain(&target_text(target)), most)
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

    /// What the card can show of the question.
    pub(crate) fn prompt_lines(&self, window: &Window, cx: &App) -> Option<Vec<SharedString>> {
        let pane = self.mouse.pane.size;
        let system = window.text_system();
        let font = system.resolve_font(&font(fonts::family(Settings::get(cx), system)));
        let letter = system.advance(font, TextRole::Caption.size(), 'W');
        let letter = letter.map_or(px(8.), |letter| letter.width);
        let width = WIDTH.min(pane.width - PADDING * 2.) - (PADDING + DETAILS_PADDING) * 2.;
        let height = pane.height - AROUND;
        let from = self
            .host
            .as_ref()
            .map(|host| format!("On {}", visible(host)));
        let letters = (width / letter).max(0.) as usize;
        let from = in_lines(from.into_iter().collect(), letters);
        let lines = (height / TextRole::Caption.line_height()).max(0.) as usize;
        let mut shown = self.question.as_ref()?.prompt.lines(Room {
            letters,
            lines: lines.checked_sub(from.len())?,
        })?;
        shown.extend(from);
        Some(shown)
    }

    /// While a question is there, keys only answer it.
    pub(crate) fn prompt_key(
        &mut self,
        event: &KeyDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(question) = &self.question else {
            return;
        };
        if event.is_held {
            // It may be down since before the question.
            return;
        }
        let last = question.asked.max(self.last_key.unwrap_or(question.asked));
        match event.keystroke.key.as_str() {
            "enter" if last.elapsed() > CALM && self.prompt_lines(window, cx).is_some() => {
                self.accept_prompt(cx)
            }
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
        let card = match self.prompt_lines(window, cx) {
            Some(lines) => {
                let accept = button("accept", prompt.accept(), danger)
                    .on_click(cx.listener(|view, _, _, cx| view.accept_prompt(cx)));
                let always = prompt.always().map(|label| {
                    button("always", label, text)
                        .on_click(cx.listener(|view, _, _, cx| view.always_accept(cx)))
                });
                card(prompt.title(), lines, vec![cancel, accept], window, cx)
                    .children(always.map(|always| div().flex().child(always)))
            }
            None => {
                let why = "This pane is too small to show all of it.".into();
                card(prompt.title(), vec![why], vec![cancel], window, cx)
            }
        };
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
        div().child(line)
    });
    let details = div()
        .p(DETAILS_PADDING)
        .rounded(px(8.0))
        .bg(theme.surfaces.popup_field)
        .text_color(theme.surfaces.text_secondary)
        .text_role(TextRole::Caption)
        .font_family(fonts::family(Settings::get(cx), cx.text_system()))
        .children(details);
    popup(Elevation::Popup, window, cx)
        .occlude()
        .w(WIDTH)
        .max_w_full()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(title)
        .when(has_details, |card| card.child(details))
        .child(div().flex().gap(px(8.0)).children(buttons))
}

pub fn button(id: &'static str, label: impl Into<SharedString>, color: Hsla) -> Stateful<Div> {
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
        .child(label.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_paste_shows_its_start() {
        let text: String = (1..=10).map(|line| format!("line {line}\n")).collect();
        let details = Prompt::Paste(text).details(400);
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
        let details = Prompt::Program(target).details(400);
        assert_eq!(details, ["run.sh", "/a/long/folder"]);
    }

    #[test]
    fn hidden_characters_do_not_reach_the_card() {
        let details = Prompt::Paste("a\x1bb\u{202E}\rc".into()).details(400);
        assert_eq!(details, ["a\\u{1b}b\\u{202e}", "c"]);
        let file = |name: &str| Target::File {
            path: format!("/f/{name}").into(),
            line: None,
            column: None,
        };
        let details = Prompt::Program(file("a\u{200b}\u{5d0}.sh")).details(400);
        assert_eq!(details[0], "a\\u{200b}\\u{5d0}.sh");
        let link = Target::Address("https://a.b/\u{202e}é".into());
        assert_eq!(
            Prompt::Link(link).details(400),
            ["https://a.b/%E2%80%AE%C3%A9"]
        );
    }

    #[test]
    fn a_long_address_shows_its_end_and_its_length() {
        let app = |address: &str| Prompt::App(Target::App(address.into()), "ssh".into());
        let short = format!("ssh://trusted/{}", "a".repeat(300));
        assert_eq!(app(&short).details(400), [short]);
        let long = format!("ssh://trusted/{}evil", "a".repeat(1000));
        let details = app(&long).details(400);
        assert!(details[0].starts_with("ssh://trusted/a"));
        assert_eq!(details[1], "… 618 more characters …");
        assert!(details[2].ends_with("aevil"));
    }

    #[test]
    fn a_small_card_shows_less_but_always_the_end() {
        let address = format!("ssh://trusted/{}evil", "a ".repeat(500));
        let prompt = Prompt::App(Target::App(address), "ssh".into());
        let lines = |lines| prompt.lines(Room { letters: 38, lines });
        for room in [20, 9, 6, 3] {
            let lines = lines(room).unwrap();
            assert!(lines.len() <= room, "{lines:?}");
            assert!(lines.last().unwrap().ends_with("evil"));
        }
        assert_eq!(lines(2), None);
    }

    #[test]
    fn always_says_for_which_links() {
        let always = |scheme: &str| {
            let target = Target::App(format!("{scheme}:x"));
            Prompt::App(target, scheme.into()).always()
        };
        assert_eq!(always("ssh").unwrap(), "Always Open All ssh Links");
        assert_eq!(always(&"a".repeat(80)), None);
    }
}
