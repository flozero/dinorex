//! The sessions that have lost their last tab. The server keeps them, empty.

use rex_client::{SessionId, State};
use std::collections::HashMap;
use std::time::Instant;

/// Watches them until it is sure that nothing is lost when they close.
#[derive(Default)]
pub struct Emptied {
    sessions: Vec<SessionId>,
    /// Until when something can come back to a session: what was closed there needs it.
    kept: HashMap<SessionId, Instant>,
}

impl Emptied {
    pub fn keep(&mut self, session: SessionId, until: Instant) {
        self.kept.insert(session, until);
    }

    /// Nothing can come back any more.
    pub fn let_go(&mut self) {
        self.kept.clear();
    }

    /// The sessions to close now. The state shows a tab as gone before the server has agreed: only
    /// a settled session is really empty.
    pub fn update(&mut self, before: &State, now: &State, time: Instant) -> Vec<SessionId> {
        if !now.is_connected() {
            return Vec::new();
        }
        if before.is_connected() && is_same_server(before, now) {
            let sessions = before.sessions.iter();
            let had_tabs = sessions.filter(|session| !session.windows.is_empty());
            self.sessions
                .extend(had_tabs.map(|session| session.id.clone()));
        }
        let is_empty = |id: &SessionId| {
            let session = now.session(id);
            session.is_some_and(|session| session.windows.is_empty())
        };
        self.sessions.retain(is_empty);
        self.sessions.sort();
        self.sessions.dedup();
        self.kept.retain(|_, until| time < *until);
        let is_over = |id: &mut SessionId| {
            let is_settled = now.session(id).is_some_and(|session| session.settled);
            is_settled && !self.kept.contains_key(id)
        };
        self.sessions.extract_if(.., is_over).collect()
    }
}

/// Another run of the server may not have the tabs again.
fn is_same_server(before: &State, now: &State) -> bool {
    let instance = |state: &State| Some(state.server.as_ref()?.instance_id.clone());
    instance(before) == instance(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_client::{ConnectionState, Session};
    use serde_json::json;
    use std::sync::Arc;
    use std::time::Duration;

    /// A server with one session that has this many tabs.
    fn state(tabs: usize, settled: bool) -> State {
        let tab = |number| json!({"window_id": format!("window:{number}")});
        let tabs: Vec<_> = (0..tabs).map(tab).collect();
        let session = json!({"session_id": "session:1", "revision": 1, "windows": tabs});
        let session: Session = serde_json::from_value(session).unwrap();
        State {
            connection: ConnectionState::Connected,
            sessions: vec![Arc::new(Session { settled, ..session })],
            ..State::default()
        }
    }

    #[test]
    fn a_session_closes_once_the_server_says_it_is_empty() {
        let mut emptied = Emptied::default();
        let (full, leaving, empty) = (state(1, true), state(0, false), state(0, true));
        assert_eq!(emptied.update(&full, &leaving, Instant::now()), []);
        assert_eq!(
            emptied.update(&leaving, &empty, Instant::now()),
            [SessionId::new("session:1")]
        );
        assert_eq!(emptied.update(&empty, &empty, Instant::now()), []);
    }

    #[test]
    fn a_session_whose_tab_comes_back_stays() {
        let mut emptied = Emptied::default();
        let (full, leaving) = (state(1, true), state(0, false));
        assert_eq!(emptied.update(&full, &leaving, Instant::now()), []);
        assert_eq!(emptied.update(&leaving, &full, Instant::now()), []);
        assert_eq!(emptied.update(&full, &full, Instant::now()), []);
    }

    #[test]
    fn a_session_that_was_always_empty_stays() {
        let mut emptied = Emptied::default();
        let empty = state(0, true);
        assert_eq!(
            emptied.update(&State::default(), &empty, Instant::now()),
            []
        );
        assert_eq!(emptied.update(&empty, &empty, Instant::now()), []);
    }

    #[test]
    fn a_cut_does_not_close_a_session() {
        let mut emptied = Emptied::default();
        let (full, leaving, empty) = (state(1, true), state(0, false), state(0, true));
        emptied.update(&full, &leaving, Instant::now());
        let cut = State {
            connection: ConnectionState::Connecting,
            ..empty.clone()
        };
        assert_eq!(emptied.update(&leaving, &cut, Instant::now()), []);
        assert_eq!(emptied.update(&cut, &empty, Instant::now()).len(), 1);
    }

    #[test]
    fn a_session_waits_for_what_can_come_back() {
        const LIMIT: Duration = Duration::from_secs(60);
        let mut emptied = Emptied::default();
        let now = Instant::now();
        let (full, empty) = (state(1, true), state(0, true));
        let session = SessionId::new("session:1");
        emptied.keep(session.clone(), now + LIMIT);
        assert_eq!(emptied.update(&full, &empty, now), []);
        assert_eq!(emptied.update(&empty, &empty, now + LIMIT).len(), 1);

        emptied.keep(session, now + LIMIT);
        emptied.update(&full, &empty, now);
        emptied.let_go();
        assert_eq!(emptied.update(&empty, &empty, now).len(), 1);
    }
}
