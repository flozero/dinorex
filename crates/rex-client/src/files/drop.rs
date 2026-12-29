//! Content that is dropped on a block, or pasted. The server decides where it goes, and types
//! the paths, quoted for the program that runs.

use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::task::spawn_blocking;

use super::pack::Source;
use super::send::{send, sources};
use crate::calls::parse;
use crate::data::{BYTES_PROTOCOL, Data};
use crate::ids::*;
use crate::rex::{Reply, Rex};
use crate::shared::Shared;
use crate::transfer::{Meter, Transfer};
use crate::view::or_default;
use crate::{Error, Result};

/// A larger text goes over a connection of its own.
const SMALL_TEXT: usize = 48 * 1024;

/// Something to give to a block.
#[derive(Clone, Debug, PartialEq)]
pub enum Dropped {
    /// A file or a folder of this computer.
    Path(PathBuf),
    /// A file that is only in memory, such as a picture of the clipboard.
    File {
        name: String,
        content: Bytes,
    },
    Text(String),
}

/// A cell of a block, from 0 at its top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Cell {
    pub x: u16,
    pub y: u16,
}

/// Something that can be dragged out of a block.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DragItem {
    /// `file`, `directory` or `data`.
    pub kind: String,
    pub name: Option<String>,
    pub mime: Option<String>,
    pub size: Option<u64>,
    /// Where it is, on the machine of the block.
    pub path: Option<String>,
    /// The stream that has its content.
    #[serde(rename = "ref")]
    pub(super) source: Option<String>,
}

/// An item as the server wants it.
struct Item {
    item: Value,
    source: Option<Source>,
}

impl Rex {
    /// Gives files and text to a block whose `drop` list takes them. Without `at`, it is a paste.
    ///
    /// A terminal gets the paths of the files, typed once all of them are there: a copy in the
    /// folder of the shell when it waits at a prompt, else in a folder of the server. It takes
    /// 100 MB for each file and 2 MB of text now: above, the message of the error says so.
    pub fn drop_on(
        &self,
        session: &SessionId,
        block: &BlockId,
        at: Option<Cell>,
        content: Vec<Dropped>,
    ) -> Transfer<()> {
        let (session, block) = (session.clone(), block.clone());
        let near = self.shares_files_with(&session, &block);
        self.transfer(async move |shared, meter| {
            let block = BlockId(shared.real_id(block.as_str()).await?);
            let mut items = Vec::new();
            for content in content {
                items.push(item(content, near, &meter).await?);
            }
            give(&shared, &session, &block, at, items, &meter).await?;
            Ok(())
        })
    }

    /// What can be dragged from this cell. Nothing is an empty list.
    pub fn drag(&self, session: &SessionId, block: &BlockId, at: Cell) -> Reply<Vec<DragItem>> {
        #[derive(Deserialize)]
        struct Dragged {
            #[serde(default, deserialize_with = "or_default")]
            items: Vec<DragItem>,
        }
        let dragged = self.ask_block::<Dragged>(session, block, "drag", json!({ "at": at }));
        self.spawn(async move { Ok(dragged.await?.items) })
    }

    /// Whether the block sees the files of this computer, so that a path is enough.
    pub fn shares_files_with(&self, session: &SessionId, block: &BlockId) -> bool {
        let state = self.state();
        let found = state.session(session);
        let block = found.and_then(|session| session.block(&self.known(block)).cloned());
        let here = state
            .server
            .as_ref()
            .and_then(|server| server.host_id.as_ref());
        self.shared.same_computer
            && here.is_some()
            && block.is_some_and(|block| block.host_id.as_ref() == here)
    }
}

async fn item(content: Dropped, near: bool, meter: &Meter) -> Result<Item> {
    let source = match content {
        Dropped::Text(text) if text.len() <= SMALL_TEXT => {
            let data = STANDARD.encode(&text);
            let item = json!({"kind": "data", "mime": "text/plain", "data": data});
            return Ok(Item { item, source: None });
        }
        Dropped::Text(text) => {
            let item = json!({"kind": "data", "mime": "text/plain", "size": text.len()});
            let source = Source::Memory {
                name: "text".into(),
                content: text.into(),
            };
            source.count(meter)?;
            let source = Some(source);
            return Ok(Item { item, source });
        }
        Dropped::Path(path) if near => {
            // Only its name and its size: nothing is copied, so nothing is counted.
            let looking = spawn_blocking(move || {
                let whole = std::path::absolute(&path).map_err(|e| Error::file(&path, &e))?;
                Ok::<_, Error>((Source::new(&path)?, whole))
            });
            let (source, whole) = looking.await.map_err(|_| Error::Closed)??;
            let mut item = describe(&source);
            item["path"] = whole.to_str().unwrap_or_default().into();
            let source = Some(source);
            return Ok(Item { item, source });
        }
        Dropped::Path(path) => sources(vec![path], meter).await?.remove(0),
        Dropped::File { name, content } => {
            let source = Source::Memory { name, content };
            source.count(meter)?;
            source
        }
    };
    Ok(Item {
        item: describe(&source),
        source: Some(source),
    })
}

fn describe(source: &Source) -> Value {
    let kind = if source.is_folder() {
        "directory"
    } else {
        "file"
    };
    let mut item = json!({"kind": kind, "name": source.name()});
    if let Some(size) = source.size() {
        item["size"] = size.into();
    }
    item
}

/// Drops files on a block and sends what they hold. Returns what was left out.
pub(super) async fn drop_items(
    shared: &Shared,
    session: &SessionId,
    block: &BlockId,
    at: Option<Cell>,
    sources: Vec<Source>,
    meter: &Meter,
) -> Result<Vec<PathBuf>> {
    let to_item = |source: Source| Item {
        item: describe(&source),
        source: Some(source),
    };
    let items = sources.into_iter().map(to_item).collect();
    give(shared, session, block, at, items, meter).await
}

async fn give(
    shared: &Shared,
    session: &SessionId,
    block: &BlockId,
    at: Option<Cell>,
    items: Vec<Item>,
    meter: &Meter,
) -> Result<Vec<PathBuf>> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default, deserialize_with = "or_default")]
        send: Vec<Wanted>,
    }
    /// The server wants the content of this item.
    #[derive(Deserialize)]
    struct Wanted {
        item: usize,
        #[serde(rename = "ref")]
        data: String,
    }
    let described: Vec<&Value> = items.iter().map(|item| &item.item).collect();
    let mut args = json!({ "items": described });
    if let Some(at) = at {
        args["at"] = json!(at);
    }
    let answer = shared.call_block(session, block, "drop", args).await?;
    let answer: Answer = parse("drop", answer.payload)?;
    let mut skipped = Vec::new();
    for wanted in answer.send {
        let source = items.get(wanted.item).and_then(|item| item.source.clone());
        let source = source.ok_or(Error::BadAnswer {
            method: "drop".into(),
        })?;
        let data = Data::open(shared, session, block, &wanted.data, BYTES_PROTOCOL).await?;
        skipped.extend(send(data, source, meter).await?);
    }
    Ok(skipped)
}
