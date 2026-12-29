//! Programs that ask to read the clipboard. The user answers each time, or once in the settings.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dinorex_term::{ClipboardQuery, Terminal};
use dinorex_ui::{Access, Settings};
use gpui::{ClipboardItem, Context, Task};
use rex_client::Process;
use serde_json::json;

use crate::prompt::Prompt;
use crate::view::{TerminalEvent, TerminalView};

/// A question of a program, for the user.
pub struct Request {
    query: ClipboardQuery,
    program: Option<Process>,
}

impl Request {
    pub fn program(&self) -> Option<String> {
        self.program.as_ref().map(|program| program.name.clone())
    }
}

pub fn follow(terminal: &Terminal, cx: &Context<TerminalView>) -> Task<()> {
    let mut queries = terminal.clipboard_queries();
    cx.spawn(async move |view, cx| {
        while let Some(query) = queries.next().await {
            let Ok(program) = view.read_with(cx, |view, _| view.running()) else {
                return;
            };
            let program = program.await;
            let request = Request { query, program };
            let asked = view.update(cx, |view, cx| view.ask_to_read_clipboard(request, cx));
            if asked.is_err() {
                return;
            }
        }
    })
}

impl TerminalView {
    /// Only a program of the terminal in use can ask, and one thing at a time. The others get no
    /// answer, as with a refusal.
    fn ask_to_read_clipboard(&mut self, request: Request, cx: &mut Context<Self>) {
        if !self.told_focus || self.question.is_some() {
            return;
        }
        match Settings::get(cx).clipboard_access {
            // The setting is for the programs of this computer.
            Access::Always if self.host.is_some() => self.ask(Prompt::ReadClipboard(request), cx),
            Access::Ask => self.ask(Prompt::ReadClipboard(request), cx),
            Access::Always => self.give_clipboard(request, cx),
            Access::Never => {}
        }
    }

    /// The program in the foreground now. The state of the client can be a little behind.
    fn running(&self) -> impl Future<Output = Option<Process>> + use<> {
        let processes = self.rex.processes(&self.session, &self.block);
        async move { processes.await.ok()?.foreground }
    }

    /// The user said yes, now or in the settings.
    pub(crate) fn give_clipboard(&mut self, request: Request, cx: &mut Context<Self>) {
        let read = match request.query.is_primary() {
            true => cx.read_from_primary_async(),
            false => {
                let read = cx.read_from_clipboard_async();
                cx.background_executor()
                    .spawn(async move { read.await.ok().flatten() })
            }
        };
        cx.spawn(async move |view, cx| {
            let text = read.await.as_ref().and_then(ClipboardItem::text);
            let answer = STANDARD.encode(text.unwrap_or_default());
            let data = json!({ "data": request.query.answer(&answer) });
            // Last, because reading can take time: the answer would be typed in the shell or in
            // another program.
            let Ok(running) = view.read_with(cx, |view, _| view.running()) else {
                return;
            };
            if !is_same(request.program.as_ref(), running.await.as_ref()) {
                let _ = view.update(cx, |_, cx| cx.emit(TerminalEvent::ClipboardKept));
                return;
            }
            let write = |view: &TerminalView| {
                view.rex
                    .call_block(&view.session, &view.block, "write", data)
            };
            let Ok(written) = view.read_with(cx, |view, _| write(view)) else {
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

/// Two programs that nobody knows are not the same one.
fn is_same(asked: Option<&Process>, running: Option<&Process>) -> bool {
    asked.is_some_and(|asked| running.is_some_and(|running| running.pid == asked.pid))
}
