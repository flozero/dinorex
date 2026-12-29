//! What the terminals that are not on screen showed when the user last saw them.

use super::Core;
use gpui::Context;
use rex_client::{BlockId, State};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

/// The text of a screen in short: 0 when it is empty.
pub type Screen = u64;

#[derive(Default)]
pub struct Screens {
    seen: HashMap<BlockId, Screen>,
    /// The run of the server they come from.
    server: Option<String>,
}

impl Screens {
    /// True when the user has not seen what the screen shows now.
    pub fn is_news(&self, block: &BlockId, now: Screen) -> bool {
        now != 0 && self.seen.get(block) != Some(&now)
    }

    pub fn update(&mut self, state: &State) {
        let exists = |block: &BlockId| state.session_of(block).is_some();
        self.seen.retain(|block, _| exists(block));
    }

    /// True once for each run of the server: what is written there is new to nobody.
    pub fn starts_over(&mut self, state: &State) -> bool {
        let Some(server) = state.server.as_ref().filter(|_| state.is_connected()) else {
            return false;
        };
        let instance = Some(server.instance_id.clone());
        std::mem::replace(&mut self.server, instance.clone()) != instance
    }
}

/// Spaces and lines do not count: another size cuts the same text elsewhere.
fn screen(text: &str) -> Screen {
    let mut letters = text.chars().filter(|letter| !letter.is_whitespace());
    let Some(first) = letters.next() else {
        return 0;
    };
    let mut hasher = DefaultHasher::new();
    first.hash(&mut hasher);
    letters.for_each(|letter| letter.hash(&mut hasher));
    hasher.finish().max(1)
}

impl Core {
    /// The user knows what these terminals show now.
    pub fn saw(&mut self, blocks: Vec<BlockId>, cx: &mut Context<Self>) {
        for block in blocks {
            let now = self.screen(&block);
            cx.spawn(async move |core, cx| {
                if let Some(now) = now.await {
                    // It fails only when the app is closing.
                    let _ = core.update(cx, |core, _| core.screens.seen.insert(block, now));
                }
            })
            .detach();
        }
    }

    /// What was written before the first connection is not news.
    pub(super) fn saw_everything(&mut self, cx: &mut Context<Self>) {
        let sessions = self.state.sessions.iter();
        let windows = sessions.flat_map(|session| &session.windows);
        let blocks = windows.flat_map(rex_client::Window::blocks);
        let ids: Vec<_> = blocks.map(|block| block.id.clone()).collect();
        self.saw(ids, cx);
    }

    /// Asks the server what a terminal shows. `None` when it does not answer, or for a block
    /// that is not a terminal.
    pub(super) fn screen(&self, block: &BlockId) -> impl Future<Output = Option<Screen>> + use<> {
        let session = self.state.session_of(block);
        let reply = session.map(|session| {
            // From the first line of the screen: the text before it does not change alone.
            let area = serde_json::json!({"from": {"tag": "active", "x": 0, "y": 0}});
            let args = serde_json::json!({"area": area, "trim": true});
            self.rex.call_block(&session.id, block, "format", args)
        });
        async move {
            let answer = reply?.await.ok()?;
            Some(screen(answer.get("content")?.as_str()?))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_is_news_when_its_text_changed() {
        let block = BlockId::new("one");
        let mut screens = Screens::default();
        assert!(screens.is_news(&block, screen("$ make\ndone")));
        assert!(!screens.is_news(&block, screen("  \n ")));
        screens.seen.insert(block.clone(), screen("$ make"));
        assert!(screens.is_news(&block, screen("$ make\ndone")));
        assert!(!screens.is_news(&block, screen("$ ma\nke")));
    }
}
