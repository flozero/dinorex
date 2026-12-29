//! Reads the tar archive of a download. The server is not trusted: nothing is written outside
//! the folder of the copy.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{File, OpenOptions, Permissions};
use std::io::{self, Read};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use bytes::{Buf, Bytes};
use tar::EntryType;
use tokio::sync::mpsc;

use super::archive::{Entries, Entry};
use crate::transfer::Meter;
use crate::{Error, Result};

/// What an archive had.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Unpacked {
    /// The names at the top, in their order.
    pub roots: Vec<OsString>,
    /// Links that lead out of the copy, and what is not a file.
    pub skipped: Vec<PathBuf>,
}

/// Unpacks into an empty folder that belongs to this copy alone.
pub(super) fn unpack(from: impl Read, folder: &Path, meter: &Meter) -> Result<Unpacked> {
    let mut entries = Entries::new(from);
    let mut unpacked = Unpacked::default();
    // Only what is inside these is accepted, so no path can pass through a link.
    let mut folders = HashSet::from([PathBuf::new()]);
    while let Some(entry) = entries.next().map_err(broken)? {
        meter.check()?;
        let name = entry.name.clone();
        let inside = name.parent().is_some_and(|parent| folders.contains(parent));
        if !is_plain(&name) || !inside {
            let name = name.display();
            return Err(Error::Stopped(format!("it sent an unsafe name: {name}")));
        }
        let path = folder.join(&name);
        let failed = |error: io::Error| match error.kind() {
            io::ErrorKind::BrokenPipe => Error::ConnectionLost,
            _ => Error::file(&name, &error),
        };
        match entry.kind {
            EntryType::Directory => {
                std::fs::create_dir(&path).map_err(failed)?;
                folders.insert(name.clone());
            }
            EntryType::Regular | EntryType::Continuous => {
                write_file(&entry, entries.content(&entry), &path, meter).map_err(failed)?;
            }
            EntryType::Symlink => {
                if !stays_inside(&name, &entry.link) {
                    unpacked.skipped.push(name);
                    continue;
                }
                std::os::unix::fs::symlink(&entry.link, &path).map_err(failed)?;
            }
            _ => {
                unpacked.skipped.push(name);
                continue;
            }
        }
        meter.add(0, 1);
        if name.components().count() == 1 {
            unpacked.roots.push(name.into_os_string());
        }
    }
    Ok(unpacked)
}

fn broken(error: io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::BrokenPipe => Error::ConnectionLost,
        _ => Error::Stopped("its archive cannot be read".into()),
    }
}

fn is_plain(path: &Path) -> bool {
    let plain = |part| matches!(part, Component::Normal(_));
    path.components().next().is_some() && path.components().all(plain)
}

/// Whether a link leads to something of the same file or folder at the top. It can only go up at
/// its start: after the name of another link, `..` could lead anywhere.
fn stays_inside(link: &Path, target: &Path) -> bool {
    // The folders it can leave: the ones it is in, without the top one.
    let depth = link.components().count().checked_sub(2);
    let is_up = |part: &Component| *part == Component::ParentDir;
    let up = target.components().take_while(is_up).count();
    let mut rest = target.components().skip(up);
    depth.is_some_and(|depth| up <= depth)
        && rest.all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
}

fn write_file(entry: &Entry, mut content: impl Read, path: &Path, meter: &Meter) -> io::Result<()> {
    // Fails when the same name comes twice.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    if io::copy(&mut content, &mut Counting(&mut file, meter))? < entry.size {
        return Err(io::ErrorKind::BrokenPipe.into());
    }
    // No bits that change who runs it.
    file.set_permissions(Permissions::from_mode(entry.mode & 0o777))?;
    file.set_modified(UNIX_EPOCH + Duration::from_secs(entry.modified))
}

struct Counting<'a>(&'a mut File, &'a Meter);

impl io::Write for Counting<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // The copy was cancelled, and nobody waits for this error.
        if self.1.check().is_err() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let count = self.0.write(bytes)?;
        self.1.add(count as u64, 0);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// What comes from the connection.
pub(super) enum Part {
    Bytes(Bytes),
    /// The server says that all of it was sent.
    Complete,
}

/// Reads the parts as one file. Fails when they stop before `Complete`.
pub(super) struct PartReader {
    parts: mpsc::Receiver<Part>,
    part: Bytes,
    complete: bool,
}

impl PartReader {
    pub fn new(parts: mpsc::Receiver<Part>) -> Self {
        PartReader {
            parts,
            part: Bytes::new(),
            complete: false,
        }
    }

    /// Skips what is left, up to the word of the server that all is well.
    pub fn finish(mut self) -> Result<()> {
        io::copy(&mut self, &mut io::sink())
            .map(|_| ())
            .map_err(|_| Error::ConnectionLost)
    }
}

impl Read for PartReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        while self.part.is_empty() && !self.complete {
            match self.parts.blocking_recv() {
                Some(Part::Bytes(part)) => self.part = part,
                Some(Part::Complete) => self.complete = true,
                None => return Err(io::ErrorKind::BrokenPipe.into()),
            }
        }
        let count = buffer.len().min(self.part.len());
        self.part.copy_to_slice(&mut buffer[..count]);
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use tar::{Builder, Header};

    use super::*;
    use crate::files::place::Hidden;
    use crate::transfer::test_meter;

    /// Writes names that `Builder` refuses to write.
    fn entry(archive: &mut Builder<Vec<u8>>, kind: EntryType, name: &str, link: &str, body: &str) {
        let mut header = Header::new_gnu();
        header.set_entry_type(kind);
        header.set_mode(0o4755);
        header.set_size(body.len() as u64);
        let fields = header.as_old_mut();
        fields.name[..name.len()].copy_from_slice(name.as_bytes());
        fields.linkname[..link.len()].copy_from_slice(link.as_bytes());
        header.set_cksum();
        archive.append(&header, body.as_bytes()).unwrap();
    }

    fn unpacked(write: impl Fn(&mut Builder<Vec<u8>>)) -> (Result<Unpacked>, Hidden) {
        let mut archive = Builder::new(Vec::new());
        write(&mut archive);
        let bytes = archive.into_inner().unwrap();
        let folder = Hidden::new(&std::env::temp_dir()).unwrap();
        let (meter, ..) = test_meter();
        (unpack(&bytes[..], folder.path(), &meter), folder)
    }

    #[test]
    fn nothing_is_written_outside() {
        use EntryType::{Directory, Regular, Symlink};
        for name in [
            "../evil",
            "/tmp/evil",
            "a/../../evil",
            "missing/evil",
            ".",
            "..",
        ] {
            let (result, _folder) = unpacked(|archive| {
                entry(archive, Directory, "a", "", "");
                entry(archive, Regular, name, "", "x");
            });
            assert!(
                matches!(result, Err(Error::Stopped(_))),
                "{name}: {result:?}"
            );
        }
        // A path through a link, even one that stays inside.
        let (result, _folder) = unpacked(|archive| {
            entry(archive, Directory, "a", "", "");
            entry(archive, Directory, "a/b", "", "");
            entry(archive, Symlink, "a/link", "b", "");
            entry(archive, Regular, "a/link/evil", "", "x");
        });
        assert!(matches!(result, Err(Error::Stopped(_))), "{result:?}");
    }

    #[test]
    fn a_name_that_comes_twice_is_an_error() {
        let (result, _folder) = unpacked(|archive| {
            entry(archive, EntryType::Regular, "a", "", "1");
            entry(archive, EntryType::Regular, "a", "", "2");
        });
        assert!(matches!(result, Err(Error::File { .. })), "{result:?}");
    }

    #[test]
    fn links_and_devices_that_are_not_safe_are_left_out() {
        let (result, folder) = unpacked(|archive| {
            entry(archive, EntryType::Directory, "a", "", "");
            entry(archive, EntryType::Regular, "a/run", "", "hi");
            entry(archive, EntryType::Symlink, "a/good", "run", "");
            entry(archive, EntryType::Symlink, "a/bad", "../../etc", "");
            entry(archive, EntryType::Symlink, "a/worse", "/etc/passwd", "");
            entry(archive, EntryType::Fifo, "a/pipe", "", "");
            entry(archive, EntryType::Link, "a/hard", "/etc/passwd", "");
        });
        let result = result.unwrap();
        assert_eq!(result.roots, ["a"]);
        let skipped = ["a/bad", "a/worse", "a/pipe", "a/hard"].map(PathBuf::from);
        assert_eq!(result.skipped, skipped);
        let run = folder.path().join("a/good");
        assert_eq!(std::fs::read_to_string(&run).unwrap(), "hi");
        let mode = std::fs::metadata(run).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o755);
    }

    #[test]
    fn links_can_only_go_up_at_their_start() {
        let inside = |link: &str, target: &str| stays_inside(Path::new(link), Path::new(target));
        assert!(inside("a/b/link", "../c"));
        assert!(!inside("a/b/link", "../../c"));
        assert!(!inside("a/link", "b/../../../c"));
        assert!(!inside("a/link", "other-link/.."));
        assert!(!inside("link", "file"));
    }

    #[test]
    fn an_archive_that_stops_is_a_lost_connection() {
        let (sender, parts) = mpsc::channel(1);
        sender.try_send(Part::Bytes(vec![0; 100].into())).unwrap();
        drop(sender);
        let mut reader = PartReader::new(parts);
        let folder = Hidden::new(&std::env::temp_dir()).unwrap();
        let (meter, ..) = test_meter();
        let result = unpack(&mut reader, folder.path(), &meter);
        assert_eq!(result, Err(Error::ConnectionLost));
        assert_eq!(reader.finish(), Err(Error::ConnectionLost));
    }
}
