//! Closing panes, tabs and sessions: the question before it, and Undo Close after it.

use super::rename::{known_pane, known_tab};
use super::{Named, Popup, Workspace};
use crate::close_card::CloseCard;
use crate::core::Concern;
use crate::hosts::HostId;
use crate::{failure, prompts, windows};
use dinorex_ui::{ConfirmClose, Notice, NoticeKind, Settings, Target};
use gpui::{App, AppContext, Context, Window};
use rex_client::{BlockId, Rex, Session, SessionId, Window as Tab, WindowId};

/// The notice with the Undo button.
const CLOSED: &str = "closed";

/// Things to close together, all in one session.
#[derive(Clone, Debug, PartialEq)]
pub enum Closing {
    Panes(SessionId, Vec<BlockId>),
    Tabs(SessionId, Vec<WindowId>),
    Session(SessionId),
}

impl Closing {
    pub fn session(&self) -> &SessionId {
        let (Self::Panes(session, _) | Self::Tabs(session, _) | Self::Session(session)) = self;
        session
    }

    fn count(&self) -> usize {
        match self {
            Self::Panes(_, panes) => panes.len(),
            Self::Tabs(_, tabs) => tabs.len(),
            Self::Session(_) => 1,
        }
    }

    /// `Tab`, or `3 Tabs`.
    pub fn name(&self) -> String {
        let one = match self {
            Self::Panes(..) => "Pane",
            Self::Tabs(..) => "Tab",
            Self::Session(_) => "Session",
        };
        match self.count() {
            1 => one.to_owned(),
            count => format!("{count} {one}s"),
        }
    }

    /// Where the question points: at the first of the things.
    fn first(&self) -> Option<Named> {
        Some(match self {
            Self::Panes(session, panes) => Named::Pane(session.clone(), panes.first()?.clone()),
            Self::Tabs(session, tabs) => Named::Tab(session.clone(), tabs.first()?.clone()),
            Self::Session(session) => Named::Session(session.clone()),
        })
    }

    /// The same with the ids of the server, once it has answered.
    fn known(self, rex: &Rex) -> Self {
        match self {
            Self::Panes(session, panes) => {
                let panes = panes.into_iter().map(|pane| known_pane(rex, pane));
                Self::Panes(session, panes.collect())
            }
            Self::Tabs(session, tabs) => {
                let tabs = tabs.into_iter().map(|tab| known_tab(rex, tab));
                Self::Tabs(session, tabs.collect())
            }
            Self::Session(_) => self,
        }
    }

    /// Every pane of a tab is the tab.
    fn or_tab(self, session: &Session) -> Self {
        let Self::Panes(id, panes) = &self else {
            return self;
        };
        let tab = panes.first().and_then(|pane| session.window_of(pane));
        match tab {
            Some(tab) if tab.blocks().all(|block| panes.contains(&block.id)) => {
                Self::Tabs(id.clone(), vec![tab.id.clone()])
            }
            _ => self,
        }
    }

    /// Every tab of a session is the session. Not while a change waits for the server: a tab that
    /// is on its way to another session may come back.
    fn or_session(self, session: &Session) -> Self {
        let Self::Tabs(id, tabs) = &self else {
            return self;
        };
        let all = session.windows.iter().all(|tab| tabs.contains(&tab.id));
        match all && session.settled {
            true => Self::Session(id.clone()),
            false => self,
        }
    }

    /// The panes that go away, and whether their tab is on screen in a window.
    fn blocks(&self, host: &HostId, session: &Session, cx: &App) -> Vec<(BlockId, bool)> {
        let goes = |tab: &Tab, block: &BlockId| match self {
            Self::Panes(_, panes) => panes.contains(block),
            Self::Tabs(_, tabs) => tabs.contains(&tab.id),
            Self::Session(_) => true,
        };
        let mut blocks = Vec::new();
        for tab in &session.windows {
            let shown = windows::shows(host, &tab.id, cx);
            for block in tab.blocks().filter(|block| goes(tab, &block.id)) {
                blocks.push((block.id.clone(), shown));
            }
        }
        blocks
    }
}

impl Workspace {
    /// Closes these things, after a question if something would be lost. Asked again while the
    /// question is on screen, it is the answer.
    pub fn ask_close(&mut self, closing: Closing, window: &mut Window, cx: &mut Context<Self>) {
        self.asking = None;
        let Some(session) = self.find(closing.session(), cx) else {
            return;
        };
        if closing.count() == 0 {
            return;
        }
        let rex = self.core.read(cx).rex().clone();
        let closing = closing.known(&rex).or_tab(&session);
        if let Some(card) = self.close_card() {
            let card = card.read(cx);
            let is_same = card.closing().clone().known(&rex) == closing;
            if is_same && !card.is_visible() {
                return;
            }
            self.close_popup(window, cx);
            if is_same {
                return self.close(closing, cx);
            }
        }
        let when = Settings::get(cx).confirm_close;
        if when == ConfirmClose::Never {
            return self.close(closing, cx);
        }
        let blocks = closing.blocks(self.host(cx), &session, cx);
        let ids: Vec<_> = blocks.iter().map(|(block, _)| block.clone()).collect();
        let core = self.core.clone();
        let concerns = core.update(cx, |core, cx| core.concerns(&ids, cx));
        if !concerns.is_empty() || when == ConfirmClose::Always {
            return self.open_question(closing, concerns, cx);
        }
        let hidden = blocks.into_iter().filter(|(_, shown)| !shown);
        let hidden: Vec<_> = hidden.map(|(block, _)| block).collect();
        if hidden.is_empty() {
            return self.close(closing, cx);
        }
        let unseen = core.update(cx, |core, cx| core.unseen(&hidden, cx));
        self.asking = Some(cx.spawn(async move |this, cx| {
            let concerns = unseen.await;
            // It fails only when the window has closed.
            let _ = this.update(cx, |this, cx| {
                this.asking = None;
                match concerns.is_empty() {
                    true => this.close(closing, cx),
                    false => this.open_question(closing, concerns, cx),
                }
            });
        }));
    }

    /// Whether a question that only the user answers is on screen, or may come in a moment.
    pub fn is_asking(&self) -> bool {
        self.asking.is_some() || self.close_card().is_some() || self.is_asking_microphone()
    }

    /// The questions of scripts have waited for the one before closing.
    pub(super) fn show_questions(&self, cx: &mut Context<Self>) {
        let prompts = prompts::shared(cx).clone();
        prompts.update(cx, |_, cx| cx.notify());
    }

    /// The user has gone on to something else.
    pub fn cancel_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking.take().is_some() {
            self.show_questions(cx);
        }
        if self.close_card().is_some() || self.is_asking_microphone() || self.is_looking() {
            let target = self.target.take();
            self.close_popup(window, cx);
            self.target = target;
        }
    }

    fn open_question(&mut self, closing: Closing, concerns: Vec<Concern>, cx: &mut Context<Self>) {
        self.asked = closing.first().map(|named| (named, Target::default()));
        let target = self.asked.as_ref().map(|(_, target)| target.clone());
        let workspace = cx.entity();
        let card = cx.new(|cx| {
            let target = target.unwrap_or_default();
            CloseCard::new(workspace, closing, concerns, target, cx)
        });
        self.open_popup(Popup::Close(card), cx);
    }

    /// Where to note the place of the button that closes this, if a question is about it.
    pub fn asked_about(&self, named: &Named) -> Option<Target> {
        let (asked, target) = self.asked.as_ref()?;
        (asked == named).then(|| target.clone())
    }

    /// Closes without a question.
    pub fn close(&mut self, closing: Closing, cx: &mut Context<Self>) {
        let Some(session) = self.find(closing.session(), cx) else {
            return;
        };
        // The answer can have come while the question was open.
        let closing = closing.known(self.core.read(cx).rex());
        let undo = Settings::get(cx).undo_close_limit;
        let name = closing.name();
        let closing = match Settings::get(cx).close_empty_sessions {
            true => closing.or_session(&session),
            false => closing,
        };
        if let Closing::Panes(id, panes) = &closing {
            self.keep_layout(id, panes, cx);
        }
        let core = self.core.clone();
        let closed: Vec<u64> = core.update(cx, |core, cx| match &closing {
            Closing::Panes(id, panes) => {
                let close = |pane| core.act(cx, |rex| rex.close_block(id, pane, undo));
                panes.iter().filter_map(close).collect()
            }
            Closing::Tabs(id, tabs) => {
                let active = session.active_window.as_ref();
                let close = |tab| core.act(cx, |rex| rex.close_window(id, tab, undo));
                active_last(tabs, active)
                    .into_iter()
                    .filter_map(close)
                    .collect()
            }
            Closing::Session(id) => {
                let close = core.act(cx, |rex| rex.close_session(id, undo));
                close.into_iter().collect()
            }
        });
        if closed.is_empty() || undo.is_zero() {
            return;
        }
        core.update(cx, |core, cx| core.note_closed(&session.id, closed, cx));
        let at = core.read(cx).last_close();
        self.undoable = at.map(|at| (core.clone(), at));
        let (workspace, host) = (cx.weak_entity(), self.host(cx).clone());
        let notice = Notice::new(NoticeKind::Info, format!("{name} Closed"))
            .about(CLOSED)
            .button("Undo", move |window, cx| {
                // It fails only when the window has closed.
                let _ = workspace.update(cx, |workspace, cx| {
                    workspace.take_focus(window, cx);
                    let undo = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                        // Something newer may have closed there since.
                        if this.core.read(cx).last_close() == at {
                            this.undo_close(cx);
                        }
                    };
                    // The window can show another host by now.
                    workspace.on_host(&host, window, cx, undo);
                });
            });
        self.notify(notice, cx);
    }

    /// Undo brings back the last thing closed in any window. An older notice must not offer it.
    pub(super) fn drop_old_undo(&mut self, cx: &mut Context<Self>) {
        let undoable = self.undoable.as_ref();
        if undoable.is_some_and(|(core, at)| core.read(cx).last_close() != Some(*at)) {
            self.undoable = None;
            self.notices
                .update(cx, |notices, cx| notices.dismiss_topic(CLOSED, cx));
        }
    }

    /// Brings back what was closed last, and shows it here. Its programs never stopped.
    pub fn undo_close(&mut self, cx: &mut Context<Self>) {
        let replies = self.core.update(cx, |core, cx| core.undo_close(cx));
        cx.spawn(async move |this, cx| {
            let mut last = None;
            for reply in replies {
                last = Some(reply.await);
            }
            // It fails only when the window has closed.
            let _ = this.update(cx, |this, cx| match last {
                Some(Ok(reopened)) => this.await_place(reopened.session, reopened.window, cx),
                Some(Err(error)) if error.code() == Some("not_found") => {
                    let notice = Notice::new(NoticeKind::Info, "Nothing to Reopen").about(CLOSED);
                    this.notify(notice, cx);
                }
                Some(Err(error)) => failure::tell(&error, cx),
                None => {}
            });
        })
        .detach();
    }

    pub fn close_current_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((session, tabs)) = self.current_tabs(cx) {
            self.ask_close(Closing::Tabs(session, tabs), window, cx);
        }
    }

    pub fn close_other_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((session, kept)) = self.current_tabs(cx) {
            let mut others = self.tabs_of(&session, cx);
            others.retain(|tab| !kept.contains(tab));
            self.ask_close(Closing::Tabs(session, others), window, cx);
        }
    }

    pub fn close_current_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = self.current_session() {
            self.ask_close(Closing::Session(session), window, cx);
        }
    }

    pub fn close_pane(
        &mut self,
        session: &SessionId,
        block: &BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let closing = Closing::Panes(session.clone(), vec![block.clone()]);
        self.ask_close(closing, window, cx);
    }

    /// Closes the current pane. A window without any tab closes itself.
    pub fn close_current_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.session(cx);
        if let Some((session, block)) = self.current_pane(cx) {
            self.close_pane(&session, &block, window, cx);
        } else if self.target.is_none() && session.is_none_or(|session| session.windows.is_empty())
        {
            // A tab that has just opened may not be on screen yet.
            window.remove_window();
        }
    }

    pub fn close_other_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((session, block)) = self.current_pane(cx) else {
            return;
        };
        let found = self.find(&session, cx);
        let tab = found.as_ref().and_then(|session| session.window_of(&block));
        let blocks = tab.into_iter().flat_map(Tab::blocks);
        let others = blocks.map(|other| other.id.clone());
        let others = others.filter(|other| *other != block).collect();
        self.ask_close(Closing::Panes(session, others), window, cx);
    }
}

/// The tab on screen goes last, so that the one used before it is not one of these.
fn active_last<'a>(tabs: &'a [WindowId], active: Option<&WindowId>) -> Vec<&'a WindowId> {
    let mut tabs: Vec<_> = tabs.iter().collect();
    tabs.sort_by_key(|tab| Some(*tab) == active);
    tabs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::{self, TestApp, showing};
    use gpui::TestAppContext;

    #[gpui::test]
    #[ignore = "needs the rex command"]
    fn a_window_closes_only_without_any_tab(cx: &mut TestAppContext) {
        let server = live::Server::start();
        let rex = TestApp::other(&server);
        let (session, _) = live::session(&rex, 1);
        let mut app = TestApp::open(&server.socket(), vec![showing(&session)], cx);
        app.rest();
        // As when the state has the id of a new tab before the answer that tells it.
        app.workspace(0, |workspace, window, cx| {
            workspace.tab = Some(WindowId::new("pending:window:0"));
            workspace.close_current_pane(window, cx);
        });
        assert_eq!(app.window_count(), 1);
    }

    #[test]
    fn the_active_tab_closes_last() {
        let tabs = ["a", "b", "c"].map(WindowId::new);
        let order = active_last(&tabs, Some(&tabs[0]));
        assert_eq!(order, [&tabs[1], &tabs[2], &tabs[0]]);
        assert_eq!(active_last(&tabs, None).len(), 3);
    }

    #[test]
    fn several_things_are_counted() {
        let session = SessionId::new("s");
        let tabs = |count| Closing::Tabs(session.clone(), vec![WindowId::new("t"); count]);
        assert_eq!(tabs(1).name(), "Tab");
        assert_eq!(tabs(3).name(), "3 Tabs");
        assert_eq!(tabs(0).first(), None);
    }
}
