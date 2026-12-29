//! Reads a tar archive, entry by entry. The `tar` crate reads the headers, but not the long names
//! that hold a line break, so the entries are followed here.

use std::ffi::OsString;
use std::io::{self, Read};
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

use tar::{EntryType, Header};

const BLOCK: u64 = 512;
/// The largest name or list of attributes. The system takes paths of 4096 bytes.
const MAX_EXTENSION: u64 = 64 * 1024;

pub(super) struct Entries<R> {
    from: R,
    /// What is left of the entry, with the bytes that fill its last block.
    left: u64,
}

pub(super) struct Entry {
    pub name: PathBuf,
    pub link: PathBuf,
    pub kind: EntryType,
    pub size: u64,
    pub mode: u32,
    /// In seconds since 1970.
    pub modified: u64,
}

/// What comes before an entry and replaces parts of its header.
#[derive(Default)]
struct Extension {
    name: Option<PathBuf>,
    link: Option<PathBuf>,
    size: Option<u64>,
}

impl<R: Read> Entries<R> {
    pub fn new(from: R) -> Self {
        Entries { from, left: 0 }
    }

    /// The next entry, after what is left of this one. `None` at the end of the archive.
    pub fn next(&mut self) -> io::Result<Option<Entry>> {
        let mut extension = Extension::default();
        loop {
            self.skip()?;
            let mut header = Header::new_old();
            self.from.read_exact(header.as_mut_bytes())?;
            if header.as_bytes().iter().all(|byte| *byte == 0) {
                return Ok(None);
            }
            check(&header)?;
            let size = header.entry_size()?;
            let kind = header.entry_type();
            if kind.is_gnu_longname() || kind.is_gnu_longlink() || is_attributes(kind) {
                if size > MAX_EXTENSION {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.left = size.next_multiple_of(BLOCK);
                let mut text = Vec::new();
                self.by_ref(size).read_to_end(&mut text)?;
                match kind {
                    EntryType::GNULongName => extension.name = Some(path(cut(text))),
                    EntryType::GNULongLink => extension.link = Some(path(cut(text))),
                    EntryType::XHeader => extension.read(&text)?,
                    // Attributes of the whole archive.
                    _ => {}
                }
                continue;
            }
            let size = extension.size.unwrap_or(size);
            let blocks = size.checked_next_multiple_of(BLOCK);
            self.left = blocks.ok_or(io::ErrorKind::InvalidData)?;
            let link = header.link_name_bytes().unwrap_or_default().into_owned();
            return Ok(Some(Entry {
                name: extension
                    .name
                    .unwrap_or_else(|| path(header.path_bytes().into_owned())),
                link: extension.link.unwrap_or_else(|| path(link)),
                kind,
                size,
                mode: header.mode().unwrap_or(match kind {
                    EntryType::Directory => 0o755,
                    _ => 0o644,
                }),
                modified: header.mtime().unwrap_or(0),
            }));
        }
    }

    /// The content of the entry.
    pub fn content(&mut self, entry: &Entry) -> impl Read {
        self.by_ref(entry.size)
    }

    fn by_ref(&mut self, size: u64) -> io::Take<Content<'_, R>> {
        Content(self).take(size)
    }

    fn skip(&mut self) -> io::Result<()> {
        let left = self.left;
        let skipped = io::copy(&mut self.by_ref(left), &mut io::sink())?;
        match skipped == left {
            true => Ok(()),
            false => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}

struct Content<'a, R>(&'a mut Entries<R>);

impl<R: Read> Read for Content<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.0.from.read(buffer)?;
        self.0.left -= count as u64;
        Ok(count)
    }
}

fn is_attributes(kind: EntryType) -> bool {
    kind.is_pax_local_extensions() || kind.is_pax_global_extensions()
}

/// The sum of the bytes of the header, where its own field counts as spaces.
fn check(header: &Header) -> io::Result<()> {
    let bytes = header.as_bytes();
    let sum = |bytes: &[u8]| bytes.iter().map(|byte| u32::from(*byte)).sum::<u32>();
    let found = sum(&bytes[..148]) + 8 * u32::from(b' ') + sum(&bytes[156..]);
    match header.cksum()? == found {
        true => Ok(()),
        false => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// Up to the first zero, which ends a name.
fn cut(mut text: Vec<u8>) -> Vec<u8> {
    let end = text.iter().position(|byte| *byte == 0);
    text.truncate(end.unwrap_or(text.len()));
    text
}

fn path(text: Vec<u8>) -> PathBuf {
    OsString::from_vec(text).into()
}

impl Extension {
    /// Each record is `length key=value` and a line break. The length counts all of it, so the
    /// value can hold anything.
    fn read(&mut self, mut records: &[u8]) -> io::Result<()> {
        while !records.is_empty() {
            let (key, value, rest) = record(records).ok_or(io::ErrorKind::InvalidData)?;
            match key {
                b"path" => self.name = Some(path(value.to_vec())),
                b"linkpath" => self.link = Some(path(value.to_vec())),
                b"size" => self.size = std::str::from_utf8(value).unwrap_or("").parse().ok(),
                _ => {}
            }
            records = rest;
        }
        Ok(())
    }
}

fn record(records: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let space = records.iter().position(|byte| *byte == b' ')?;
    let length: usize = std::str::from_utf8(&records[..space]).ok()?.parse().ok()?;
    let (record, rest) = records.split_at_checked(length)?;
    let record = record.get(space + 1..)?.strip_suffix(b"\n")?;
    let equals = record.iter().position(|byte| *byte == b'=')?;
    Some((&record[..equals], &record[equals + 1..], rest))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tar::Builder;

    use super::*;

    #[test]
    fn follows_long_names_and_skips_what_is_not_read() {
        let mut archive = Builder::new(Vec::new());
        let long = "n".repeat(300);
        let mut header = Header::new_gnu();
        header.set_size(700);
        header.set_mode(0o640);
        archive
            .append_data(&mut header, &long, &[1; 700][..])
            .unwrap();
        let mut attributes = Vec::new();
        for (key, value) in [("path", "a\nb=c"), ("size", "3")] {
            // The length counts its own two digits.
            let length = key.len() + value.len() + 5;
            attributes.extend(format!("{length} {key}={value}\n").into_bytes());
        }
        let mut header = Header::new_ustar();
        header.set_entry_type(EntryType::XHeader);
        header.set_size(attributes.len() as u64);
        header.set_cksum();
        archive.append(&header, &attributes[..]).unwrap();
        let mut header = Header::new_ustar();
        header.set_path("short").unwrap();
        header.set_size(3);
        header.set_cksum();
        archive.append(&header, &b"abc"[..]).unwrap();
        let archive = archive.into_inner().unwrap();

        let mut entries = Entries::new(&archive[..]);
        let first = entries.next().unwrap().unwrap();
        assert_eq!(first.name, Path::new(&long));
        assert_eq!((first.size, first.mode), (700, 0o640));
        let second = entries.next().unwrap().unwrap();
        assert_eq!(second.name, Path::new("a\nb=c"));
        let mut content = String::new();
        entries
            .content(&second)
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, "abc");
        assert!(entries.next().unwrap().is_none());
    }

    #[test]
    fn a_broken_header_is_an_error() {
        assert!(Entries::new(&[7; 1024][..]).next().is_err());
        assert!(Entries::new(&[0; 100][..]).next().is_err());
        let mut extension = Extension::default();
        for records in ["999 path=a\n", "x path=a\n", "9 path=a ", "3 a\n"] {
            assert!(extension.read(records.as_bytes()).is_err(), "{records}");
        }
    }
}
