use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::spawn_blocking;

use super::archive::Entries;
use super::place::{Hidden, place};
use super::unpack::{Expected, Part, PartReader, protect, too_much, unpack};
use super::{FS_FLAVOR, QUEUE, literal, new_ref};
use crate::data::{Data, Received};
use crate::helper::Helper;
use crate::ids::*;
use crate::rex::Rex;
use crate::shared::Shared;
use crate::transfer::{Meter, Transfer};
use crate::{Error, Result};

/// The most that an archive holds around one entry: its headers, its names and what fills its last
/// block.
const AROUND_ENTRY: u64 = 16 * 1024;
/// What ends an archive, and what a server may add to it.
const AROUND_ARCHIVE: u64 = 64 * 1024;
/// The server walks through whole folders before it answers.
const BEGIN_TIMEOUT: Duration = Duration::from_secs(60 * 60);
/// The limits of a dragged folder, for which the server says no numbers. The disk keeps this room.
const MAX_ENTRIES: u64 = 1_000_000;
const SPARE_ROOM: u64 = 1024 * 1024 * 1024;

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
    /// or start with `~/`, and end with a name: the server cannot send anything under another one.
    /// They appear together, once all of them are there.
    pub fn download(
        &self,
        session: &SessionId,
        paths: &[&str],
        folder: &Path,
    ) -> Transfer<Downloaded> {
        let names: Result<Vec<OsString>> = paths.iter().map(|path| last_name(path)).collect();
        let paths: Vec<String> = paths.iter().map(|path| literal(path)).collect();
        let (session, folder) = (session.clone(), folder.to_owned());
        self.transfer(async move |shared, meter| {
            let names = names?;
            let files = Helper::new(&shared, &session, FS_FLAVOR, json!({})).await?;
            let ready = begin(&files, &paths, true).await?;
            meter.add_total(ready.size, ready.entries);
            if ready.size > room(&folder).await? {
                return Err(no_room(&folder));
            }
            let expected = Expected {
                names,
                entries: ready.entries,
                size: ready.size,
            };
            let data = Data::with_ticket(&shared, &ready.ticket).await?;
            receive(&shared, data, folder, expected, meter).await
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
            let is_folder = item.kind == "directory";
            let name = item
                .name
                .as_deref()
                .ok_or(Error::Unable("it has no name".into()))?;
            if !is_one_name(name) {
                return Err(Error::Stopped("it gave a name that is not safe".into()));
            }
            let size = item.size.unwrap_or(0);
            meter.add_total(size, 0);
            let room = room(&folder).await?;
            if size > room {
                return Err(no_room(&folder));
            }
            let expected = Expected {
                names: vec![name.into()],
                entries: if is_folder { MAX_ENTRIES } else { 1 },
                // Its size is from the drag: a file can grow since then.
                size: room.saturating_sub(SPARE_ROOM).max(size),
            };
            let protocol = crate::data::BYTES_PROTOCOL;
            let data = Data::open(&shared, &session, &block, &source, protocol).await?;
            receive(&shared, data, folder, expected, meter).await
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
                if archive.len() as u64 > ready.size.saturating_add(AROUND_ARCHIVE) {
                    return Err(too_much());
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
    files
        .call_within("download_begin", args, BEGIN_TIMEOUT)
        .await
}

/// The name that the server must give to what this path leads to.
fn last_name(path: &str) -> Result<OsString> {
    let whole = Path::new(path);
    // `~` alone stands for a folder whose name only the server knows.
    let is_home = path.starts_with('~') && whole.components().count() == 1;
    let name = whole.file_name().filter(|_| !is_home);
    let why = || Error::Unable(format!("{path}: only what has a name can be copied"));
    name.map(|name| name.to_owned()).ok_or_else(why)
}

fn is_one_name(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(first)) if first == name)
        && parts.next().is_none()
}

fn only_file(archive: &[u8]) -> Option<Bytes> {
    use std::io::Read;
    let mut entries = Entries::new(archive);
    let entry = entries.next().ok()??;
    let mut content = Vec::new();
    entries.content(&entry).read_to_end(&mut content).ok()?;
    (content.len() as u64 == entry.size).then(|| content.into())
}

/// How many bytes this disk can still take.
async fn room(folder: &Path) -> Result<u64> {
    let folder = folder.to_owned();
    let asking = spawn_blocking(move || match rustix::fs::statvfs(&folder) {
        Ok(disk) => Ok(disk.f_bavail.saturating_mul(disk.f_frsize)),
        Err(error) => Err(Error::file(&folder, &error.into())),
    });
    asking.await.map_err(|_| Error::Closed)?
}

fn no_room(folder: &Path) -> Error {
    Error::File {
        path: folder.to_owned(),
        reason: "not enough room on this disk".into(),
    }
}

/// Unpacks on a thread of its own. When this is dropped, the parts stop, and the thread removes
/// what it wrote.
async fn receive(
    shared: &Shared,
    mut data: Data,
    folder: PathBuf,
    expected: Expected,
    meter: Meter,
) -> Result<Downloaded> {
    let around = expected.entries.saturating_mul(AROUND_ENTRY);
    let most = expected
        .size
        .saturating_add(around)
        .saturating_add(AROUND_ARCHIVE);
    let (sender, parts) = mpsc::channel(QUEUE);
    let busy = shared.transfers.enter();
    let mut unpacking = spawn_blocking(move || {
        // Until the hidden folder is gone.
        let _busy = busy;
        save(PartReader::new(parts), &folder, expected, &meter)
    });
    let mut came: u64 = 0;
    let reading = async {
        loop {
            let part = match data.next().await? {
                Received::Part(part) => {
                    came += part.len() as u64;
                    if came > most {
                        return Err(too_much());
                    }
                    Part::Bytes(part)
                }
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

/// Unpacks out of sight, then puts everything under its name.
fn save(
    mut parts: PartReader,
    folder: &Path,
    expected: Expected,
    meter: &Meter,
) -> Result<Downloaded> {
    let hidden = Hidden::new(folder)?;
    let unpacked = unpack(&mut parts, hidden.path(), expected, meter)?;
    parts.finish()?;
    let mut paths = Vec::new();
    for root in &unpacked.roots {
        let path = place(&hidden.path().join(root), folder, root)?;
        // The deepest first: the ones around it must still let us in.
        for (name, mode) in unpacked.protected.iter().rev() {
            let Ok(inside) = name.strip_prefix(root) else {
                continue;
            };
            if let Err(error) = protect(&path.join(inside), *mode) {
                log::warn!("a folder keeps a wider mode: {}", error.kind());
            }
        }
        paths.push(path);
    }
    Ok(Downloaded {
        paths,
        skipped: unpacked.skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_needs_a_name() {
        for path in ["~", "~/", "~bob", "/", "/a/..", "..", "", "~/.."] {
            assert!(last_name(path).is_err(), "{path}");
        }
        for path in ["/a/b", "/a/b/", "~/b", "/a/../b", "b"] {
            assert_eq!(last_name(path).unwrap(), "b", "{path}");
        }
        assert_eq!(last_name("/a/[x]*").unwrap(), "[x]*");
    }

    #[test]
    fn the_name_of_a_dragged_item_is_not_a_path() {
        assert!(is_one_name("report.pdf"));
        for name in ["", ".", "..", "/", "/a", "a/b", "a/", "./a", "../a"] {
            assert!(!is_one_name(name), "{name}");
        }
    }
}
