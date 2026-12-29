//! What a notification says: what happens, then where, then the words of the program.

use super::rules::sentence;
use crate::core::{Core, News, What};
use crate::untrusted::{clean, without_icons};
use rex_client::{Block, Session, Window};

const NAME: usize = 80;
/// Of a tab, and of a session: both fit in the two lines that the desktop always shows.
const PLACE: usize = 40;

/// The title and the body.
pub fn texts(news: &News, core: &Core) -> Option<(String, String)> {
    let session = core.state().session(&news.session)?;
    let block = session.block(&news.block)?;
    let place = place(core, session, session.window(&news.tab)?);
    let (title, words) = match &news.what {
        What::Status(report) | What::Message(report) => {
            let words = report.message.as_deref().unwrap_or_default();
            (sentence(&name(core, block), report), words)
        }
        What::Notification { title, body } => match without_icons(title) {
            title if title.trim().is_empty() => (name(core, block), &**body),
            title => (clean(&title, usize::MAX), &**body),
        },
        What::Bell => return None,
    };
    let body = match clean(&without_icons(words), usize::MAX) {
        words if words.is_empty() => place,
        words => format!("{place}\n{words}"),
    };
    Some((title, body))
}

fn name(core: &Core, block: &Block) -> String {
    match clean(&without_icons(&core.program_name(block)), NAME) {
        name if name.is_empty() => "A program".to_owned(),
        name => name,
    }
}

fn place(core: &Core, session: &Session, tab: &Window) -> String {
    let tab = clean(&without_icons(&core.tab(tab).title.plain()), PLACE);
    format!("{tab} · {}", clean(&without_icons(&session.label), PLACE))
}
