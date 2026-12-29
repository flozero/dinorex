//! Asks for another name of a session, a tab or a pane.

use super::{Choice, Content, Then};
use crate::workspace::{Named, Workspace};
use dinorex_ui::picker::{Mode, Page};
use gpui::{App, Context};

pub struct Rename {
    what: Named,
    before: String,
    typed: String,
}

impl Rename {
    /// `None` when it is not there any more.
    pub fn new(what: Named, workspace: &Workspace, cx: &App) -> Option<Self> {
        let before = workspace.name_of(&what, cx)?;
        Some(Self {
            what,
            typed: before.clone(),
            before,
        })
    }
}

impl Content for Rename {
    fn page(&self, _: &Workspace, _: &App) -> Page {
        let title = match self.what {
            Named::Session(_) => "Rename Session",
            Named::Tab(..) => "Rename Tab",
            Named::Pane(..) => "Rename Pane",
        };
        let confirm = match self.typed.trim() {
            "" => "Use the Default Name",
            _ => "Rename to",
        };
        let mode = Mode::Text {
            confirm: confirm.into(),
        };
        let mut page = Page::new("rename", "Name", Vec::new())
            .titled(title)
            .mode(mode);
        page.text = self.before.clone().into();
        page
    }

    fn typed(&mut self, text: &str, _: &mut Workspace, _: &mut Context<Workspace>) {
        self.typed = text.to_owned();
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, _: &mut Context<Workspace>) -> Then {
        let Choice::Text(name) = choice else {
            return Then::Stay;
        };
        // A title that the user did not change must go on following the program, that can have
        // changed it since.
        if [&*name, name.trim()].contains(&&*self.before) {
            return Then::close();
        }
        let what = self.what.clone();
        Then::act(move |workspace, _, cx| workspace.rename(&what, name.trim(), cx))
    }
}
