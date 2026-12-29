//! What a host needs from the user: an answer for `ssh`, something to do elsewhere, or a choice
//! after an error.

use super::{Choice, Content, Then};
use crate::hosts::{self, HostId, HostStatus};
use crate::settings::Route;
use crate::workspace::Workspace;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Mode, Page, Section};
use gpui::{App, ClipboardItem, Context, SharedString, Window};
use rex_client::{Error, Question, QuestionKind, Secret};

const PAGE: &str = "host:";
const YES: &str = "yes";
const NO: &str = "no";
const OPEN: &str = "open";
const COPY: &str = "copy";
const RETRY: &str = "retry";
const INSTALL: &str = "install";
const EDIT: &str = "edit";
const DISCONNECT: &str = "disconnect";

/// It is about one moment of the host: it goes away when that is over.
pub struct HostPage {
    host: HostId,
    name: SharedString,
    status: HostStatus,
}

impl HostPage {
    /// `None` when there is nothing to do.
    pub fn new(host: &HostId, cx: &App) -> Option<Self> {
        let found = hosts::get(host, cx)?;
        let status = hosts::status(found, cx);
        (status.needs_user() || status.can_retry()).then(|| Self {
            host: host.clone(),
            name: found.name(),
            status,
        })
    }

    fn id(&self) -> String {
        match &self.status {
            HostStatus::Asks(question) => format!("{PAGE}{}:{}", self.host, question.id),
            _ => format!("{PAGE}{}", self.host),
        }
    }

    fn items(&self) -> Vec<Item> {
        let retry = Item::new(RETRY, "Try Again").icon(Icon::Retry);
        let edit = Item::new(EDIT, "Edit Host…").icon(Icon::Gear);
        let disconnect = Item::new(DISCONNECT, "Disconnect").icon(Icon::Close);
        match &self.status {
            HostStatus::Asks(Question { kind, .. }) => match kind {
                QuestionKind::Secret => vec![],
                QuestionKind::HostKey => vec![
                    Item::new(NO, "Do Not Connect"),
                    Item::new(YES, "Trust This Host and Connect"),
                ],
                QuestionKind::Confirm => vec![Item::new(YES, "Yes"), Item::new(NO, "No")],
            },
            HostStatus::Waits(said) => {
                let link = the_link(said).map(|link| {
                    let item = Item::new(OPEN, "Open the Link").icon(Icon::Link);
                    item.subtitle(link.to_owned())
                });
                let copy = Item::new(COPY, "Copy the Message").icon(Icon::Document);
                link.into_iter().chain([copy, disconnect]).collect()
            }
            HostStatus::Failed(Error::NoRex) => vec![
                Item::new(INSTALL, "Install Rex There…")
                    .icon(Icon::Terminal)
                    .subtitle("In a tab of this computer. Nothing is installed before you agree."),
                retry,
                edit,
                disconnect,
            ],
            _ => {
                let copy = Item::new(COPY, "Copy the Error").icon(Icon::Document);
                vec![retry, copy, edit, disconnect]
            }
        }
    }
}

impl Content for HostPage {
    fn page(&self, _: &Workspace, _: &App) -> Page {
        let sections = vec![Section::new(self.items())];
        let mut page = Page::new(self.id(), "", sections).titled(self.name.clone());
        let text = self.status.text();
        let details = self.status.details().filter(|details| *details != text);
        page.message = Some(match &self.status {
            HostStatus::Asks(question) if question.again => {
                format!("That was not accepted.\n{}", question.text).into()
            }
            HostStatus::Asks(question) => question.text.clone().into(),
            HostStatus::Waits(said) => said.clone().into(),
            _ => match details {
                Some(details) => format!("{text}\n\n{details}").into(),
                None => text.into(),
            },
        });
        if let HostStatus::Asks(question) = &self.status {
            // Words of another computer: the user must know whose they are.
            page.note = Some(format!("Asked by ssh for {}", self.name).into());
            if question.kind == QuestionKind::Secret {
                page.secret = true;
                page.placeholder = "Not kept anywhere".into();
                page.mode = Mode::Text {
                    confirm: "Continue".into(),
                };
            }
        }
        page.unasked = true;
        page
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        let host = self.host.clone();
        let item = match choice {
            Choice::Text(text) => {
                self.answer(Some(Secret::new(text.to_string())), cx);
                return Then::close();
            }
            Choice::Item(item) => item,
            _ => return Then::Stay,
        };
        match &*item {
            YES => self.answer(Some(Secret::new("yes".to_owned())), cx),
            NO => self.answer(None, cx),
            OPEN => {
                let said = self.status.details().unwrap_or_default();
                if let Some(link) = the_link(&said) {
                    cx.open_url(link);
                }
                return Then::Stay;
            }
            COPY => {
                let text = self.status.details().unwrap_or_default();
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            RETRY => hosts::shared(cx)
                .clone()
                .update(cx, |hosts, cx| hosts.retry(&host, cx)),
            DISCONNECT => hosts::shared(cx)
                .clone()
                .update(cx, |hosts, cx| hosts.disconnect(&host, cx)),
            EDIT => {
                let route = Route::named("remote_hosts");
                return Then::act(move |w, window, cx| w.open_settings(route, window, cx));
            }
            INSTALL => {
                return Then::act(move |w, window, cx| {
                    hosts::actions::install_rex(&host, w, window, cx)
                });
            }
            _ => {}
        }
        Then::close()
    }
}

impl HostPage {
    fn answer(&self, answer: Option<Secret>, cx: &App) {
        let core = hosts::get(&self.host, cx).and_then(|host| host.core.as_ref());
        if let (HostStatus::Asks(question), Some(core)) = (&self.status, core) {
            core.read(cx).rex().answer_way(question.id, answer);
        }
    }
}

impl Workspace {
    /// Takes away the pages about something that is over.
    pub(crate) fn follow_host_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.palette.iter().flat_map(|palette| &palette.pages);
        let shown = shown.filter(|(id, _)| id.starts_with(PAGE));
        let shown: Vec<_> = shown.map(|(id, _)| id.clone()).collect();
        if shown.is_empty() {
            return;
        }
        let hosts = hosts::list(cx).iter();
        let pages = hosts.filter_map(|host| HostPage::new(&host.id, cx));
        let open: Vec<_> = pages.map(|page| page.id()).collect();
        for id in shown.iter().filter(|id| !open.contains(&id.to_string())) {
            self.remove_page(id, window, cx);
        }
    }
}

/// The only `https` address of this text. With several, the user reads and chooses himself.
fn the_link(said: &str) -> Option<&str> {
    let mut links = said
        .split_whitespace()
        .filter(|word| word.starts_with("https://"));
    let link = links.next()?.trim_end_matches(['.', ',', ')']);
    links.next().is_none().then_some(link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_opens_only_when_it_is_alone() {
        let one = "To sign in, visit https://login.example/a/b.\nWaiting…";
        assert_eq!(the_link(one), Some("https://login.example/a/b"));
        assert_eq!(the_link("https://a.example https://b.example"), None);
        assert_eq!(the_link("file:///etc/passwd http://a.example"), None);
    }
}
