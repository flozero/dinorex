//! Programs that ask to read the clipboard. The user answers each time.

use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dinorex_term::{ClipboardQuery, Terminal};
use gpui::{ClipboardItem, Context, Task};
use rex_client::Process;
use serde_json::json;

use crate::prompt::Prompt;
use crate::view::{TerminalEvent, TerminalView};

/// A question can come while the user types: Enter only answers after this long without a key.
const CALM: Duration = Duration::from_millis(500);

/// A question of a program, for the user.
pub struct Request {
    query: ClipboardQuery,
    program: Option<Process>,
    asked: Instant,
}

impl Request {
    pub fn program(&self) -> Option<String> {
        self.program.as_ref().map(|program| program.name.clone())
    }

    /// Whether the user has had the time to see it.
    pub fn is_seen(&self, last_key: Option<Instant>) -> bool {
        let last = last_key.map_or(self.asked, |key| key.max(self.asked));
        last.elapsed() > CALM
    }
}

pub fn follow(terminal: &Terminal, cx: &Context<TerminalView>) -> Task<()> {
    let mut queries = terminal.clipboard_queries();
    cx.spawn(async move |view, cx| {
        while let Some(query) = queries.next().await {
            let asked = view.update(cx, |view, cx| view.ask_to_read_clipboard(query, cx));
            if asked.is_err() {
                return;
            }
        }
    })
}

impl TerminalView {
    /// Only a program of the terminal in use can ask, and one thing at a time. The others get no
    /// answer, as with a refusal.
    fn ask_to_read_clipboard(&mut self, query: ClipboardQuery, cx: &mut Context<Self>) {
        if self.told_focus && self.prompt.is_none() {
            self.prompt = Some(Prompt::ReadClipboard(Request {
                query,
                program: self.program(),
                asked: Instant::now(),
            }));
            cx.notify();
        }
    }

    fn program(&self) -> Option<Process> {
        let state = self.rex.state();
        state.blocks.get(&self.block)?.process.clone()
    }

    /// The user said yes.
    pub(crate) fn give_clipboard(&mut self, request: Request, cx: &mut Context<Self>) {
        let pid = |program: Option<Process>| program.map(|program| program.pid);
        // The answer would be typed in the shell or in another program.
        if pid(request.program) != pid(self.program()) {
            return;
        }
        let read = match request.query.is_primary() {
            true => cx.read_from_primary_async(),
            false => {
                let read = cx.read_from_clipboard_async();
                cx.background_executor()
                    .spawn(async move { read.await.ok().flatten() })
            }
        };
        let query = request.query;
        cx.spawn(async move |view, cx| {
            let text = read.await.as_ref().and_then(ClipboardItem::text);
            let answer = query.answer(&STANDARD.encode(text.unwrap_or_default()));
            let Ok(written) = view.read_with(cx, |view, _| {
                let data = json!({ "data": answer });
                view.rex
                    .call_block(&view.session, &view.block, "write", data)
            }) else {
                return;
            };
            match written.await {
                Err(rex_client::Error::TooLarge { .. }) => {
                    let _ = view.update(cx, |_, cx| cx.emit(TerminalEvent::PasteTooLarge));
                }
                Err(error) => log::debug!("the clipboard was not given: {error}"),
                Ok(_) => {}
            }
        })
        .detach();
    }
}
