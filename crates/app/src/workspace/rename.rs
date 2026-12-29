//! What an action is about, and its name.

use super::Workspace;
use crate::palette::Rename;
use gpui::{App, Context, Window};
use rex_client::{BlockId, Made, Rex, SessionId, WindowId};

#[derive(Clone, Debug, PartialEq)]
pub enum Named {
    Tab(SessionId, WindowId),
    Session(SessionId),
    Pane(SessionId, BlockId),
}

impl Named {
    pub fn session(&self) -> &SessionId {
        let (Self::Tab(session, _) | Self::Session(session) | Self::Pane(session, _)) = self;
        session
    }

    /// The same with the id of the server, once it has answered.
    pub fn known(self, rex: &Rex) -> Self {
        match self {
            Self::Tab(session, tab) => Self::Tab(session, known_tab(rex, tab)),
            Self::Pane(session, pane) => Self::Pane(session, known_pane(rex, pane)),
            Self::Session(_) => self,
        }
    }
}

/// The id of the server for this tab, once it has answered.
pub fn known_tab(rex: &Rex, tab: WindowId) -> WindowId {
    match rex.made_window(&tab) {
        Made::As(id) => id,
        Made::Waiting | Made::Refused => tab,
    }
}

pub fn known_pane(rex: &Rex, pane: BlockId) -> BlockId {
    match rex.made_block(&pane) {
        Made::As(id) => id,
        Made::Waiting | Made::Refused => pane,
    }
}

impl Workspace {
    pub fn start_rename(&mut self, what: Named, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = Rename::new(what, self, cx) {
            self.open_page(page, window, cx);
        }
    }

    /// What the actions are about now: the current pane, else the session.
    pub fn here(&self, cx: &App) -> Option<Named> {
        match self.current_pane(cx) {
            Some((session, pane)) => Some(Named::Pane(session, pane)),
            None => self.current_session().map(Named::Session),
        }
    }

    /// Runs this with actions about `target`, wherever the focus is.
    pub fn with_target<R>(&mut self, target: Named, run: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.target.replace(target);
        let result = run(self);
        self.target = before;
        result
    }

    /// Why nothing can be done about this: it is not there any more.
    pub fn missing(&self, named: &Named, cx: &App) -> Option<&'static str> {
        let Some(session) = self.find(named.session(), cx) else {
            return Some("There is no such session.");
        };
        let (is_there, why) = match named {
            Named::Session(_) => return None,
            Named::Tab(_, tab) => (session.window(tab).is_some(), "There is no such tab."),
            Named::Pane(_, pane) => (session.block(pane).is_some(), "There is no such pane."),
        };
        (!is_there).then_some(why)
    }

    pub fn name_of(&self, what: &Named, cx: &App) -> Option<String> {
        let core = self.core.read(cx);
        let what = what.clone().known(core.rex());
        match &what {
            Named::Session(id) => Some(core.state().session(id)?.label.clone()),
            Named::Tab(session, id) => {
                let window = core.state().session(session)?.window(id)?;
                Some(core.tab(window).title.text.to_string())
            }
            Named::Pane(session, id) => {
                let block = core.state().session(session)?.block(id)?;
                Some(core.block_title(block).text.to_string())
            }
        }
    }

    /// An empty name brings the default one back.
    pub fn rename(&mut self, what: &Named, name: &str, cx: &mut Context<Self>) {
        let what = what.clone().known(self.core.read(cx).rex());
        if self.missing(&what, cx).is_some() {
            return;
        }
        self.core.update(cx, |core, cx| match &what {
            Named::Session(id) => core.act(cx, |rex| rex.label_session(id, name)),
            Named::Tab(session, id) => core.act(cx, |rex| rex.label_window(session, id, name)),
            Named::Pane(session, id) => core.act(cx, |rex| rex.label_block(session, id, name)),
        });
    }
}
