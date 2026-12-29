//! Reads the tar archive of a download. The server is not trusted: nothing is written outside
//! the folder of the copy.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use bytes::{Buf, Bytes};
use tar::EntryType;
use tokio::sync::mpsc;

use super::archive::{Entries, Entry};
use crate::transfer::Meter;
use crate::{Error, Result};

/// The longest path that the system takes.
const LONGEST_PATH: usize = 4096;
/// The memory for the names of folders, and of what is left out: about 400 000 of them.
const NAMES_ROOM: usize = 64 * 1024 * 1024;
/// What a name takes besides its text, with room to spare.
const AROUND_NAME: usize = 64;
/// What the owner of a folder needs to put something in it.
const OWNER: u32 = 0o700;

/// What the archive may hold. Anything else is refused.
#[derive(Clone, Debug)]
pub(super) struct Expected {
    /// The names at the top, once each.
    pub names: Vec<OsString>,
    /// Files, folders and links.
    pub entries: u64,
    /// The bytes of all the files.
    pub size: u64,
}

/// What an archive had.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Unpacked {
    /// The names at the top, in their order.
    pub roots: Vec<OsString>,
    /// Links that lead out of the copy, and what is not a file.
    pub skipped: Vec<PathBuf>,
    /// The folders that their owner cannot change, a folder before the ones in it. They must
    /// have their mode last: see [`protect`].
    pub protected: Vec<(PathBuf, u32)>,
}

/// Unpacks into an empty folder that belongs to this copy alone.
pub(super) fn unpack(
    from: impl Read,
    folder: &Path,
    mut expected: Expected,
    meter: &Meter,
) -> Result<Unpacked> {
    let mut entries = Entries::new(from);
    let mut unpacked = Unpacked::default();
    // Only what is inside these is accepted, so no path can pass through a link.
    let mut folders = HashSet::from([PathBuf::new()]);
    let mut names_room = NAMES_ROOM;
    while let Some(entry) = entries.next().map_err(broken)? {
        meter.check()?;
        let name = entry.name.clone();
        let inside = name.parent().is_some_and(|parent| folders.contains(parent));
        if !is_plain(&name) || !inside {
            return Err(Error::Stopped("it sent a name that is not safe".into()));
        }
        if name.components().count() == 1 {
            // The names come from what the user asked for, never from the server.
            let asked = expected.names.iter().position(|one| *one == *name);
            let asked = asked.ok_or(Error::Stopped("it sent something else".into()))?;
            expected.names.remove(asked);
        }
        let has_content = matches!(entry.kind, EntryType::Regular | EntryType::Continuous);
        let size = if has_content { entry.size } else { 0 };
        let left = (expected.entries.checked_sub(1)).zip(expected.size.checked_sub(size));
        (expected.entries, expected.size) = left.ok_or(too_much())?;
        let mut keep_name = || {
            let cost = name.as_os_str().len() + AROUND_NAME;
            names_room = names_room.checked_sub(cost).ok_or(too_much())?;
            Ok::<PathBuf, Error>(name.clone())
        };

        let path = folder.join(&name);
        let failed = |error: io::Error| match error.kind() {
            io::ErrorKind::BrokenPipe => Error::ConnectionLost,
            _ => Error::file(&name, &error),
        };
        match entry.kind {
            EntryType::Directory => {
                let mode = entry.mode & 0o777;
                // The system takes away what the umask of the user forbids.
                let made = DirBuilder::new().mode(mode | OWNER).create(&path);
                made.map_err(failed)?;
                if mode & OWNER != OWNER {
                    unpacked.protected.push((keep_name()?, mode));
                }
                folders.insert(keep_name()?);
            }
            EntryType::Regular | EntryType::Continuous => {
                write_file(&entry, entries.content(&entry), &path, meter).map_err(failed)?;
            }
            EntryType::Symlink if stays_inside(&name, &entry.link) => {
                std::os::unix::fs::symlink(&entry.link, &path).map_err(failed)?;
            }
            _ => {
                unpacked.skipped.push(keep_name()?);
                continue;
            }
        }
        meter.add(0, 1);
        if name.components().count() == 1 {
            unpacked.roots.push(name.into_os_string());
        }
    }
    let is_skipped = |name: &OsString| unpacked.skipped.iter().any(|path| *path == **name);
    match expected.names.iter().all(is_skipped) {
        true => Ok(unpacked),
        false => Err(Error::Stopped("it did not send everything".into())),
    }
}

pub(super) fn too_much() -> Error {
    Error::Stopped("it sent more than it said".into())
}

/// Takes from a folder what its own mode does not allow. Only once it is at its place: it cannot
/// be filled or moved after that.
pub(super) fn protect(folder: &Path, mode: u32) -> io::Result<()> {
    let now = std::fs::symlink_metadata(folder)?.permissions().mode();
    std::fs::set_permissions(folder, Permissions::from_mode(now & (mode | !0o777)))
}

fn broken(error: io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::BrokenPipe => Error::ConnectionLost,
        _ => Error::Stopped("its archive cannot be read".into()),
    }
}

fn is_plain(path: &Path) -> bool {
    let plain = |part| matches!(part, Component::Normal(_));
    path.as_os_str().as_bytes().len() <= LONGEST_PATH
        && path.components().next().is_some()
        && path.components().all(plain)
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
    // Fails when the same name comes twice. No bits that change who runs it, and the system
    // takes away what the umask of the user forbids.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(entry.mode & 0o777)
        .open(path)?;
    if io::copy(&mut content, &mut Counting(&mut file, meter))? < entry.size {
        return Err(io::ErrorKind::BrokenPipe.into());
    }
    // A date that this computer cannot hold is not worth the copy.
    if let Some(date) = UNIX_EPOCH.checked_add(Duration::from_secs(entry.modified)) {
        let _ = file.set_modified(date);
    }
    Ok(())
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

    fn expected(names: &[&str]) -> Expected {
        Expected {
            names: names.iter().map(OsString::from).collect(),
            entries: 10,
            size: 100,
        }
    }

    fn unpacked(write: impl Fn(&mut Builder<Vec<u8>>)) -> (Result<Unpacked>, Hidden) {
        unpacked_as(expected(&["a"]), write)
    }

    fn unpacked_as(
        expected: Expected,
        write: impl Fn(&mut Builder<Vec<u8>>),
    ) -> (Result<Unpacked>, Hidden) {
        let mut archive = Builder::new(Vec::new());
        write(&mut archive);
        let bytes = archive.into_inner().unwrap();
        let folder = Hidden::new(&std::env::temp_dir()).unwrap();
        let (meter, ..) = test_meter();
        (unpack(&bytes[..], folder.path(), expected, &meter), folder)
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
            entry(archive, EntryType::Directory, "a", "", "");
            entry(archive, EntryType::Regular, "a/b", "", "1");
            entry(archive, EntryType::Regular, "a/b", "", "2");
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
    fn only_what_was_asked_is_accepted() {
        use EntryType::{Directory, Regular};
        let stopped = |names: &[&str], sent: &[&str]| {
            let (result, _folder) = unpacked_as(expected(names), |archive| {
                for name in sent {
                    entry(archive, Regular, name, "", "x");
                }
            });
            matches!(result, Err(Error::Stopped(_)))
        };
        assert!(!stopped(&["report.pdf"], &["report.pdf"]));
        assert!(!stopped(&["a", "b"], &["b", "a"]));
        assert!(stopped(&["report.pdf"], &[".bash_profile"]));
        assert!(stopped(&["report.pdf"], &["report.pdf", ".bash_profile"]));
        assert!(stopped(&["a"], &["a", "a"]));
        assert!(stopped(&["a", "b"], &["a"]));

        let (result, _folder) = unpacked_as(expected(&["report.pdf"]), |archive| {
            entry(archive, Directory, ".config", "", "");
        });
        assert!(matches!(result, Err(Error::Stopped(_))), "{result:?}");
    }

    #[test]
    fn more_than_what_was_said_is_refused() {
        let few = |entries, size| Expected {
            entries,
            size,
            ..expected(&["a"])
        };
        let write = |archive: &mut Builder<Vec<u8>>| {
            entry(archive, EntryType::Directory, "a", "", "");
            entry(archive, EntryType::Regular, "a/b", "", "1234");
        };
        assert!(unpacked_as(few(2, 4), write).0.is_ok());
        assert_eq!(unpacked_as(few(1, 4), write).0, Err(too_much()));
        assert_eq!(unpacked_as(few(2, 3), write).0, Err(too_much()));
    }

    #[test]
    fn a_date_that_does_not_fit_is_left_out() {
        // Too large for this computer, then the largest that it can count.
        for modified in [u64::MAX, i64::MAX as u64] {
            let (result, folder) = unpacked(|archive| {
                let mut header = Header::new_gnu();
                header.set_path("a").unwrap();
                header.set_mode(0o600);
                header.set_size(0);
                header.set_mtime(modified);
                header.set_cksum();
                archive.append(&header, io::empty()).unwrap();
            });
            assert_eq!(result.unwrap().roots, ["a"]);
            assert!(folder.path().join("a").exists());
        }
    }

    #[test]
    fn modes_are_kept_and_never_wider_than_the_umask() {
        let folder_with = |archive: &mut Builder<Vec<u8>>, name: &str, mode| {
            let mut header = Header::new_gnu();
            header.set_entry_type(EntryType::Directory);
            header.set_path(name).unwrap();
            header.set_mode(mode);
            header.set_size(0);
            header.set_cksum();
            archive.append(&header, io::empty()).unwrap();
        };
        let (result, folder) = unpacked(|archive| {
            folder_with(archive, "a", 0o777);
            folder_with(archive, "a/secret", 0o700);
            folder_with(archive, "a/fixed", 0o500);
            folder_with(archive, "a/fixed/in", 0o500);
            let mut header = Header::new_gnu();
            header.set_path("a/open").unwrap();
            header.set_mode(0o666);
            header.set_size(0);
            header.set_cksum();
            archive.append(&header, io::empty()).unwrap();
        });
        let mode = |name: &str| {
            let metadata = std::fs::metadata(folder.path().join(name)).unwrap();
            metadata.permissions().mode() & 0o777
        };
        let plain = folder.path().join("plain");
        std::fs::create_dir(&plain).unwrap();
        std::fs::write(folder.path().join("file"), "").unwrap();
        // What the umask gives here.
        assert_eq!(mode("a"), mode("plain"));
        assert_eq!(mode("a/open"), mode("file"));
        assert_eq!(mode("a/secret"), 0o700);

        let protected = result.unwrap().protected;
        for (name, mode) in protected.iter().rev() {
            protect(&folder.path().join(name), *mode).unwrap();
        }
        assert_eq!((mode("a/fixed"), mode("a/fixed/in")), (0o500, 0o500));
        for name in ["a/fixed", "a/fixed/in"] {
            let writable = Permissions::from_mode(0o700);
            std::fs::set_permissions(folder.path().join(name), writable).unwrap();
        }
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
        let result = unpack(&mut reader, folder.path(), expected(&["a"]), &meter);
        assert_eq!(result, Err(Error::ConnectionLost));
        assert_eq!(reader.finish(), Err(Error::ConnectionLost));
    }
}
