//! Writes a file or a folder of this computer as a tar archive, without holding it in memory.

use std::fs::{File, Metadata, ReadDir};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use bytes::Bytes;
use tar::{Builder, EntryType, Header};
use tokio::sync::mpsc;

use crate::data::PART;
use crate::transfer::Meter;
use crate::{Error, Result};

/// Something to send.
#[derive(Clone, Debug)]
pub(super) enum Source {
    /// A file or a folder of this computer.
    Path {
        path: PathBuf,
        name: String,
        is_folder: bool,
        size: u64,
    },
    /// A file that is only in memory.
    Memory { name: String, content: Bytes },
}

impl Source {
    /// Follows a link: the user means what it leads to.
    pub fn new(path: &Path) -> Result<Source> {
        let metadata = std::fs::metadata(path).map_err(|error| Error::file(path, &error))?;
        let bad = |reason: &str| Error::File {
            path: path.to_owned(),
            reason: reason.into(),
        };
        if !metadata.is_file() && !metadata.is_dir() {
            return Err(bad("only files and folders can be copied"));
        }
        let name = path.file_name().ok_or(bad("it has no name"))?;
        let name = name.to_str().ok_or(bad("its name is not valid text"))?;
        Ok(Source::Path {
            path: path.to_owned(),
            name: name.to_owned(),
            is_folder: metadata.is_dir(),
            size: metadata.len(),
        })
    }

    pub fn name(&self) -> &str {
        match self {
            Source::Path { name, .. } | Source::Memory { name, .. } => name,
        }
    }

    pub fn is_folder(&self) -> bool {
        matches!(
            self,
            Source::Path {
                is_folder: true,
                ..
            }
        )
    }

    /// `None` for a folder, which must be counted.
    pub fn size(&self) -> Option<u64> {
        match self {
            Source::Path {
                is_folder: true, ..
            } => None,
            Source::Path { size, .. } => Some(*size),
            Source::Memory { content, .. } => Some(content.len() as u64),
        }
    }

    /// Adds what it holds to the total. Takes time for a large folder.
    pub fn count(&self, meter: &Meter) -> Result<()> {
        meter.add_total(self.size().unwrap_or(0), 1);
        if let Source::Path {
            path,
            is_folder: true,
            ..
        } = self
        {
            walk(path, |_, _, metadata| {
                let size = if metadata.is_file() {
                    metadata.len()
                } else {
                    0
                };
                if kind(metadata).is_some() {
                    meter.add_total(size, 1);
                }
                meter.check()
            })?;
        }
        Ok(())
    }

    /// Writes the archive. Returns what was left out: sockets, devices and pipes.
    pub fn pack(&self, to: impl Write, meter: &Meter) -> Result<Vec<PathBuf>> {
        let mut archive = Builder::new(to);
        let mut skipped = Vec::new();
        match self {
            Source::Memory { name, content } => {
                let mut header = Header::new_gnu();
                header.set_mode(0o600);
                header.set_size(content.len() as u64);
                let content = Counted::new(&content[..], content.len() as u64, meter);
                let added = archive.append_data(&mut header, name, content);
                added.map_err(|error| failed(Path::new(name), &error))?;
                meter.add(0, 1);
            }
            Source::Path { path, name, .. } => {
                let metadata =
                    std::fs::metadata(path).map_err(|error| Error::file(path, &error))?;
                let name = Path::new(name);
                add(&mut archive, path, name, &metadata, meter)?;
                if metadata.is_dir() {
                    walk(path, |path, inside, metadata| {
                        meter.check()?;
                        if kind(metadata).is_none() {
                            skipped.push(path.to_owned());
                            return Ok(());
                        }
                        add(&mut archive, path, &name.join(inside), metadata, meter)
                    })?;
                }
            }
        }
        // The writer only fails when the connection is over, and that says why.
        archive.finish().map_err(|_| Error::ConnectionLost)?;
        let mut writer = archive.into_inner().map_err(|_| Error::ConnectionLost)?;
        writer.flush().map_err(|_| Error::ConnectionLost)?;
        Ok(skipped)
    }
}

/// `None` for what is not copied.
fn kind(metadata: &Metadata) -> Option<EntryType> {
    let kind = metadata.file_type();
    if kind.is_dir() {
        Some(EntryType::Directory)
    } else if kind.is_symlink() {
        Some(EntryType::Symlink)
    } else {
        kind.is_file().then_some(EntryType::Regular)
    }
}

/// Visits everything inside a folder, a folder before what it holds. Links are not followed. The
/// second path starts from `root`.
fn walk(root: &Path, mut visit: impl FnMut(&Path, &Path, &Metadata) -> Result<()>) -> Result<()> {
    let open = |path: &Path| std::fs::read_dir(path).map_err(|error| Error::file(path, &error));
    let mut folders: Vec<(PathBuf, ReadDir)> = vec![(root.to_owned(), open(root)?)];
    while let Some((folder, entries)) = folders.last_mut() {
        let Some(entry) = entries.next() else {
            folders.pop();
            continue;
        };
        let entry = entry.map_err(|error| Error::file(folder, &error))?;
        let path = entry.path();
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            // Removed meanwhile, as programs do with their temporary files.
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(Error::file(&path, &error)),
        };
        let inside = path.strip_prefix(root).unwrap_or(&path);
        visit(&path, inside, &metadata)?;
        if metadata.is_dir() {
            match std::fs::read_dir(&path) {
                Ok(entries) => folders.push((path, entries)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(Error::file(&path, &error)),
            }
        }
    }
    Ok(())
}

fn add(
    archive: &mut Builder<impl Write>,
    path: &Path,
    name: &Path,
    metadata: &Metadata,
    meter: &Meter,
) -> Result<()> {
    let mut header = Header::new_gnu();
    header.set_metadata(metadata);
    // The names of the users of this computer mean nothing there.
    header.set_uid(0);
    header.set_gid(0);
    let added = match kind(metadata) {
        Some(EntryType::Directory) => archive.append_data(&mut header, name, io::empty()),
        Some(EntryType::Symlink) => {
            let target = std::fs::read_link(path).map_err(|error| Error::file(path, &error))?;
            archive.append_link(&mut header, name, target)
        }
        _ => {
            let file = match File::open(path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(Error::file(path, &error)),
            };
            let content = Counted::new(file, metadata.len(), meter);
            archive.append_data(&mut header, name, content)
        }
    };
    added.map_err(|error| failed(path, &error))?;
    meter.add(0, 1);
    Ok(())
}

fn failed(path: &Path, error: &io::Error) -> Error {
    match error.kind() {
        io::ErrorKind::BrokenPipe => Error::ConnectionLost,
        io::ErrorKind::Interrupted => Error::Cancelled,
        io::ErrorKind::UnexpectedEof => Error::File {
            path: path.to_owned(),
            reason: "it became smaller during the copy".into(),
        },
        // Such as a name that an archive cannot hold.
        io::ErrorKind::Other => Error::File {
            path: path.to_owned(),
            reason: error.to_string(),
        },
        _ => Error::file(path, error),
    }
}

/// Reads exactly the size that the archive says, whatever the file becomes meanwhile.
struct Counted<'a, R> {
    from: R,
    left: u64,
    meter: &'a Meter,
}

impl<'a, R> Counted<'a, R> {
    fn new(from: R, left: u64, meter: &'a Meter) -> Self {
        Counted { from, left, meter }
    }
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Ok(0);
        }
        // `Interrupted` would be tried again.
        if self.meter.check().is_err() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let most = buffer
            .len()
            .min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let count = self.from.read(&mut buffer[..most])?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= count as u64;
        self.meter.add(count as u64, 0);
        Ok(count)
    }
}

/// Cuts the archive in parts for the connection. Waits when the connection is slower.
pub(super) struct PartWriter {
    part: Vec<u8>,
    to: mpsc::Sender<Bytes>,
}

impl PartWriter {
    pub fn new(to: mpsc::Sender<Bytes>) -> Self {
        PartWriter {
            part: Vec::with_capacity(PART),
            to,
        }
    }
}

impl Write for PartWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = bytes.len().min(PART - self.part.len());
        self.part.extend_from_slice(&bytes[..count]);
        if self.part.len() == PART {
            self.flush()?;
        }
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.part.is_empty() {
            return Ok(());
        }
        let part = std::mem::replace(&mut self.part, Vec::with_capacity(PART));
        let sent = self.to.blocking_send(part.into());
        sent.map_err(|_| io::ErrorKind::BrokenPipe.into())
    }
}
