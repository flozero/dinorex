//! The questions of scripts, `rex.ui.input` and `rex.ui.pick`. Each one is a page, over the ones
//! that are open. The window used last shows them.

use super::{Choice, Content, Then};
use crate::actions::{self, Call};
use crate::prompts::{self, Answer};
use crate::windows;
use crate::workspace::Workspace;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Mode, Page, Section};
use gpui::{App, Context, SharedString, Window};
use rex_client::{Prompt, PromptItem, PromptKind};

struct Question(Prompt);

const PAGE: &str = "question:";

fn page_id(call_id: &str) -> String {
    format!("{PAGE}{call_id}")
}

impl Workspace {
    /// Shows the questions that no window shows yet, and takes away the ones that have ended.
    pub(crate) fn follow_questions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompts = prompts::shared(cx).clone();
        let shown = self.palette.iter().flat_map(|palette| &palette.pages);
        let shown = shown.filter_map(|(id, _)| id.strip_prefix(PAGE));
        let open = prompts.read(cx).open();
        let is_open = |id: &str| open.iter().any(|prompt| prompt.call_id == id);
        let ended: Vec<_> = shown.filter(|id| !is_open(id)).map(page_id).collect();
        for id in ended {
            self.remove_page(&id, window, cx);
        }
        // The one before closing comes first. `close.rs` calls this again after it.
        if windows::last(cx).map(|last| last.window_id()) != Some(self.id) || self.is_asking() {
            return;
        }
        let new = prompts.update(cx, |prompts, _| prompts.take_new());
        for prompt in new {
            // The user goes back to the open pages after it.
            if let Some(palette) = self.palette.as_mut().filter(|palette| !palette.closing) {
                palette.answers = true;
            }
            self.open_page(Question(prompt), window, cx);
            if let Some(palette) = &mut self.palette {
                palette.answers = false;
            }
        }
    }

    /// Whether a question waits for the user in this window.
    pub(crate) fn has_question(&self, cx: &App) -> bool {
        let prompts = prompts::shared(cx).read(cx);
        let mut pages = self.palette.iter().flat_map(|palette| &palette.pages);
        pages.any(|(id, _)| {
            id.strip_prefix(PAGE)
                .is_some_and(|id| prompts.is_waiting(id))
        })
    }

    /// The window closes: another one can show its questions.
    pub(crate) fn leave_questions(&mut self, cx: &mut App) {
        let Some(palette) = self.palette.take() else {
            return;
        };
        let shown = palette.pages.iter();
        let shown = shown.filter_map(|(id, _)| id.strip_prefix(PAGE));
        let shown: Vec<_> = shown.map(str::to_owned).collect();
        if !shown.is_empty() {
            let prompts = prompts::shared(cx).clone();
            prompts.update(cx, |prompts, cx| prompts.give_back(&shown, cx));
        }
    }
}

impl Question {
    fn answer(&self, answer: Answer, cx: &mut Context<Workspace>) {
        let page = page_id(&self.0.call_id);
        let prompts = prompts::shared(cx).clone();
        let call_id = &self.0.call_id;
        let sent = prompts.update(cx, |prompts, cx| prompts.answer(call_id, answer, cx));
        cx.spawn(async move |workspace, cx| {
            if let Err(error) = sent.await {
                // The question is still there. It fails only when the window has closed.
                let _ = workspace.update(cx, |workspace, cx| {
                    let why = crate::failure::sentence(&error);
                    match workspace.picker().map(|(picker, _)| picker.clone()) {
                        Some(picker) if picker.read(cx).page().id == page => {
                            picker.update(cx, |picker, cx| picker.refuse(why, cx))
                        }
                        _ => crate::failure::tell(&error, cx),
                    }
                });
            }
        })
        .detach();
    }
}

impl Content for Question {
    fn page(&self, _: &Workspace, cx: &App) -> Page {
        let id = page_id(&self.0.call_id);
        let text = |text: &Option<String>| text.clone().unwrap_or_default();
        let mut page = match &self.0.kind {
            PromptKind::Input {
                title,
                placeholder,
                value,
                confirm,
            } => {
                let confirm = confirm.clone().unwrap_or_else(|| "Use".into());
                let mode = Mode::Text {
                    confirm: confirm.into(),
                };
                let mut page = Page::new(id, text(placeholder), Vec::new())
                    .titled(title.clone())
                    .mode(mode);
                page.text = text(value).into();
                page
            }
            PromptKind::Pick {
                title,
                placeholder,
                value,
                confirm,
                multiple,
                allow_other,
                items,
            } => {
                let mode = match (multiple, allow_other) {
                    (true, _) => Mode::Several {
                        confirm: confirm.clone().unwrap_or_else(|| "Confirm".into()).into(),
                    },
                    (false, true) => Mode::OneOrText {
                        confirm: confirm.clone().unwrap_or_else(|| "Use".into()).into(),
                    },
                    (false, false) => Mode::One,
                };
                let items = items.iter().map(|asked| item(asked, *multiple));
                let sections = vec![Section::new(items.collect())];
                let mut page = Page::new(id, text(placeholder), sections)
                    .titled(title.clone())
                    .mode(mode);
                if let (Some(label), false) = (confirm, *multiple || *allow_other) {
                    page = page.enter(label.clone());
                }
                page.text = text(value).into();
                page
            }
        };
        page.note = Some(asked_by(self.0.action.as_deref(), cx));
        page.unasked = true;
        page
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        let answer = match choice {
            Choice::Item(id) => Answer::Chosen(vec![id.into()]),
            Choice::Items(ids) => Answer::Chosen(ids.into_iter().map(Into::into).collect()),
            Choice::Text(text) => Answer::Text(text.into()),
            Choice::Action { .. } => return Then::Stay,
        };
        // The page goes away when the server has taken the answer.
        self.answer(answer, cx);
        Then::Stay
    }

    fn cancel(&mut self, cx: &mut Context<Workspace>) {
        self.answer(Answer::Cancelled, cx);
    }
}

/// Which script wants to know: its text can say anything.
fn asked_by(action: Option<&str>, cx: &App) -> SharedString {
    let call = action.map(|name| Call {
        name: name.to_owned().into(),
        args: Default::default(),
    });
    let title = call.map(|call| actions::title(&call, cx));
    format!("Asked by {}", title.unwrap_or("a script".into())).into()
}

fn item(asked: &PromptItem, has_ticks: bool) -> Item {
    let title = match asked.title.is_empty() {
        true => asked.id.clone(),
        false => asked.title.clone(),
    };
    let mut item = Item::new(asked.id.clone(), title)
        .keywords(asked.id.clone())
        .checked(has_ticks && asked.selected);
    item.subtitle = asked.subtitle.clone().map(Into::into);
    item.detail = asked.detail.clone().map(Into::into);
    match &asked.icon {
        Some(name) => item.icon(icon(name)),
        None => item,
    }
}

/// The names that scripts can use. Another one gets a plain picture.
fn icon(name: &str) -> Icon {
    match name {
        "document" => Icon::Document,
        "folder" => Icon::Folder,
        "branch" => Icon::Branch,
        "terminal" => Icon::Terminal,
        "code" => Icon::Code,
        "server" => Icon::Server,
        "database" => Icon::Database,
        "package" => Icon::Package,
        "globe" => Icon::Globe,
        "link" => Icon::Link,
        "person" => Icon::Person,
        "tag" => Icon::Tag,
        "clock" => Icon::Clock,
        "star" => Icon::Star,
        "gear" => Icon::Gear,
        "plus" => Icon::Plus,
        _ => Icon::Document,
    }
}
