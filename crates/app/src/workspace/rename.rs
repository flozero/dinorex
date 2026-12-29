//! Changing the name of a tab, a session or a pane where it is written.

use super::Workspace;
use gpui::{App, AppContext, Context, Entity, Subscription, Window};
use gpui_base::input::{InputEvent, InputState};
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

pub struct Rename {
    pub what: Named,
    pub input: Entity<InputState>,
    _events: Subscription,
}

impl Workspace {
    /// The field to draw in place of this name, while it is being changed.
    pub fn rename_field(&self, what: &Named) -> Option<&Entity<InputState>> {
        let rename = self.rename.as_ref()?;
        (rename.what == *what).then_some(&rename.input)
    }

    pub fn start_rename(&mut self, what: Named, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.name_of(&what, cx) else {
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => {
                this.finish_rename(cx);
                this.take_focus(window, cx);
            }
            InputEvent::Blur => this.finish_rename(cx),
            _ => {}
        });
        self.rename = Some(Rename {
            what,
            input,
            _events: events,
        });
        cx.notify();
    }

    /// Why nothing can be done about this: it is not there any more.
    pub(super) fn missing(&self, named: &Named, cx: &App) -> Option<&'static str> {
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

    fn name_of(&self, what: &Named, cx: &Context<Self>) -> Option<String> {
        let core = self.core.read(cx);
        match what {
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
    fn finish_rename(&mut self, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else {
            return;
        };
        cx.notify();
        let name = rename.input.read(cx).value().trim().to_owned();
        // A title that nobody changed must go on following the program.
        if self.name_of(&rename.what, cx).is_none_or(|old| old == name) {
            return;
        }
        self.core.update(cx, |core, cx| match &rename.what {
            Named::Session(id) => core.act(cx, |rex| rex.label_session(id, &name)),
            Named::Tab(session, id) => core.act(cx, |rex| rex.label_window(session, id, &name)),
            Named::Pane(session, id) => core.act(cx, |rex| rex.label_block(session, id, &name)),
        });
    }

    pub fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename.take().is_some() {
            self.take_focus(window, cx);
            cx.notify();
        }
    }
}
