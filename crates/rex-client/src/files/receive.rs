use std::path::{Path, PathBuf};
use std::sync::Arc;

use bytes::Bytes;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::spawn_blocking;

use super::archive::Entries;
use super::place::{Hidden, place};
use super::unpack::{Part, PartReader, unpack};
use super::{FS_FLAVOR, QUEUE, literal, new_ref};
use crate::data::{Data, Received};
use crate::helper::Helper;
use crate::ids::*;
use crate::rex::Rex;
use crate::shared::Shared;
use crate::transfer::{Meter, Transfer};
use crate::{Error, Result};

/// Room for the headers of an archive with one file.
const HEADERS: u64 = 64 * 1024;

/// The files that came.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Downloaded {
    /// Where each asked file or folder is now. A name that was taken got a number.
    pub paths: Vec<PathBuf>,
    /// What was left out: links that lead out of the folder, and what is not a file.
    pub skipped: Vec<PathBuf>,
}

/// What the server is ready to send.
#[derive(Deserialize)]
struct Ready {
    ticket: String,
    entries: u64,
    size: u64,
}

impl Rex {
    /// Copies files and folders of the server into a folder of this computer. The paths are whole,
    /// or start with `~`. They appear together, once all of them are there.
    pub fn download(
        &self,
        session: &SessionId,
        paths: &[&str],
        folder: &Path,
    ) -> Transfer<Downloaded> {
        let paths: Vec<String> = paths.iter().map(|path| literal(path)).collect();
        let (session, folder) = (session.clone(), folder.to_owned());
        self.transfer(async move |shared, meter| {
            let files = Helper::new(&shared, &session, FS_FLAVOR, json!({})).await?;
            let ready = begin(&files, &paths, true).await?;
            meter.add_total(ready.size, ready.entries);
            has_room(&folder, ready.size)?;
            let data = Data::with_ticket(&shared, &ready.ticket).await?;
            receive(data, folder, meter).await
        })
    }

    /// Copies something that is dragged out of a block, from [`Rex::drag`].
    pub fn download_dragged(
        &self,
        session: &SessionId,
        block: &BlockId,
        item: &super::DragItem,
        folder: &Path,
    ) -> Transfer<Downloaded> {
        let (session, block) = (session.clone(), block.clone());
        let (item, folder) = (item.clone(), folder.to_owned());
        self.transfer(async move |shared: Arc<Shared>, meter: Meter| {
            let Some(source) = item.source else {
                return Err(Error::Unable("this cannot be copied".into()));
            };
            meter.add_total(item.size.unwrap_or(0), 0);
            has_room(&folder, item.size.unwrap_or(0))?;
            let protocol = crate::data::BYTES_PROTOCOL;
            let data = Data::open(&shared, &session, &block, &source, protocol).await?;
            receive(data, folder, meter).await
        })
    }

    /// Reads a file of the server in memory. Fails when it is larger than `limit` bytes.
    pub fn read_file(&self, session: &SessionId, path: &str, limit: u64) -> Transfer<Bytes> {
        let (session, path) = (session.clone(), literal(path));
        self.transfer(async move |shared, meter| {
            let files = Helper::new(&shared, &session, FS_FLAVOR, json!({})).await?;
            let ready = begin(&files, &[path], false).await?;
            if ready.size > limit {
                return Err(Error::Unable(
                    "the file is too large to be read here".into(),
                ));
            }
            meter.add_total(ready.size, 1);
            let mut data = Data::with_ticket(&shared, &ready.ticket).await?;
            let mut archive = Vec::new();
            loop {
                match data.next().await? {
                    Received::Part(part) => archive.extend_from_slice(&part),
                    Received::End => {}
                    Received::Closed => break,
                }
                // Whatever the server announced.
                if archive.len() as u64 > ready.size + HEADERS {
                    return Err(Error::Stopped("it sent more than it said".into()));
                }
            }
            let content = only_file(&archive).ok_or(Error::BadAnswer {
                method: "download_begin".into(),
            })?;
            meter.add(content.len() as u64, 1);
            Ok(content)
        })
    }
}

async fn begin(files: &Helper, paths: &[String], folders: bool) -> Result<Ready> {
    let args = json!({"ref": new_ref("download")?, "paths": paths, "recursive": folders});
    files.call("download_begin", args).await
}

fn only_file(archive: &[u8]) -> Option<Bytes> {
    use std::io::Read;
    let mut entries = Entries::new(archive);
    let entry = entries.next().ok()??;
    let mut content = Vec::new();
    entries.content(&entry).read_to_end(&mut content).ok()?;
    (content.len() as u64 == entry.size).then(|| content.into())
}

fn has_room(folder: &Path, size: u64) -> Result<()> {
    let disk = rustix::fs::statvfs(folder).map_err(|error| Error::file(folder, &error.into()))?;
    match size > disk.f_bavail.saturating_mul(disk.f_frsize) {
        true => Err(Error::File {
            path: folder.to_owned(),
            reason: "not enough room on this disk".into(),
        }),
        false => Ok(()),
    }
}

/// Unpacks on a thread of its own. When this is dropped, the parts stop, and the thread removes
/// what it wrote.
async fn receive(mut data: Data, folder: PathBuf, meter: Meter) -> Result<Downloaded> {
    let (sender, parts) = mpsc::channel(QUEUE);
    let mut unpacking = spawn_blocking(move || -> Result<Downloaded> {
        let hidden = Hidden::new(&folder)?;
        let mut reader = PartReader::new(parts);
        let unpacked = unpack(&mut reader, hidden.path(), &meter)?;
        reader.finish()?;
        let place = |name| place(&hidden.path().join(name), &folder, name);
        Ok(Downloaded {
            paths: unpacked
                .roots
                .iter()
                .map(|name| place(name))
                .collect::<Result<_>>()?,
            skipped: unpacked.skipped,
        })
    });
    let reading = async {
        loop {
            let part = match data.next().await? {
                Received::Part(part) => Part::Bytes(part),
                Received::End => continue,
                Received::Closed => Part::Complete,
            };
            let is_last = matches!(part, Part::Complete);
            // Nobody takes it when the unpacking failed, which is told below.
            if sender.send(part).await.is_err() || is_last {
                return Ok(());
            }
        }
    };
    let read: Result<()> = reading.await;
    drop(sender);
    let unpacked = (&mut unpacking).await.map_err(|_| Error::Closed)?;
    // The reason of the server is better than the end of the parts that it made.
    match (read, unpacked) {
        (Err(error), Err(Error::ConnectionLost)) => Err(error),
        (_, unpacked) => unpacked,
    }
}
