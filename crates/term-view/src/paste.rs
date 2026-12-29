//! What a paste sends, and when to ask first.

use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{ClipboardEntry, ClipboardItem, Image, ImageFormat};
use rex_client::Dropped;

/// Ends a paste for the program: what follows would be typed.
const PASTE_END: &str = "\x1b[201~";

#[derive(Debug, PartialEq)]
enum Pasted<'a> {
    Text(String),
    Paths(Vec<PathBuf>),
    Image(&'a Image),
}

/// What to send. An image is saved to a file: do not call it on the thread that draws. `None` when
/// there is nothing a terminal can take.
pub fn text(item: &ClipboardItem) -> Option<String> {
    match read(item)? {
        Pasted::Text(text) => Some(text),
        Pasted::Paths(paths) => Some(join(&paths)),
        Pasted::Image(image) => match save_image(image) {
            Ok(path) => Some(quote(&path)),
            Err(error) => {
                log::warn!("the pasted image was not saved: {error}");
                None
            }
        },
    }
}

/// The files it holds, for the server. `None` for a text, or for nothing.
pub fn files(item: &ClipboardItem) -> Option<Vec<Dropped>> {
    match read(item)? {
        Pasted::Text(_) => None,
        Pasted::Paths(paths) => Some(paths.into_iter().map(Dropped::Path).collect()),
        Pasted::Image(image) => Some(vec![Dropped::File {
            name: image_name(image),
            content: image.bytes.clone().into(),
        }]),
    }
}

fn read(item: &ClipboardItem) -> Option<Pasted<'_>> {
    let mut image = None;
    for entry in item.entries() {
        match entry {
            ClipboardEntry::String(text) if !text.text().is_empty() => {
                let text = text.text();
                return Some(match file_paths(text) {
                    Some(paths) => Pasted::Paths(paths),
                    None => Pasted::Text(text.clone()),
                });
            }
            ClipboardEntry::ExternalPaths(paths) if !paths.paths().is_empty() => {
                return Some(Pasted::Paths(paths.paths().to_vec()));
            }
            ClipboardEntry::Image(found) if image.is_none() => image = Some(found),
            _ => {}
        }
    }
    image.map(Pasted::Image)
}

/// The paths of a list of `file://` addresses. `None` for any other text.
fn file_paths(text: &str) -> Option<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for line in text.lines().filter(|line| !line.is_empty()) {
        paths.push(file_path(line)?);
    }
    (!paths.is_empty()).then_some(paths)
}

fn file_path(address: &str) -> Option<PathBuf> {
    let rest = address.strip_prefix("file://")?;
    // A computer can come first. Only this one makes sense.
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::new();
    let mut left = path.as_bytes();
    while let [first, rest @ ..] = left {
        let code = rest
            .get(..2)
            .and_then(|code| std::str::from_utf8(code).ok());
        let decoded = code.and_then(|code| u8::from_str_radix(code, 16).ok());
        match decoded.filter(|_| *first == b'%') {
            Some(byte) => {
                bytes.push(byte);
                left = &rest[2..];
            }
            None => {
                bytes.push(*first);
                left = rest;
            }
        }
    }
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

fn join(paths: &[PathBuf]) -> String {
    let quoted: Vec<String> = paths.iter().map(|path| quote(path)).collect();
    quoted.join(" ")
}

/// Writes a path so that a shell reads it as one word.
pub fn quote(path: &Path) -> String {
    let path = path.to_string_lossy();
    let plain = |character: char| character.is_alphanumeric() || "/._-+,:@%".contains(character);
    if path.chars().all(plain) {
        path.into_owned()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// True when the paste could run commands before the user reads it.
pub fn is_risky(text: &str, bracketed: bool) -> bool {
    if bracketed {
        text.contains(PASTE_END)
    } else {
        text.contains(['\n', '\r'])
    }
}

fn image_name(image: &Image) -> String {
    let extension = match image.format {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Webp => "webp",
        ImageFormat::Gif => "gif",
        ImageFormat::Svg => "svg",
        ImageFormat::Bmp => "bmp",
        ImageFormat::Tiff => "tiff",
        ImageFormat::Ico => "ico",
        ImageFormat::Pnm => "pnm",
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let name = now.map_or(0, |now| now.as_micros());
    format!("pasted-{name}.{extension}")
}

/// Saves an image where only the user can read it. Programs take its path.
fn save_image(image: &Image) -> std::io::Result<PathBuf> {
    let path = std::env::temp_dir().join(image_name(image));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    file.write_all(&image.bytes)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn text(text: &str) -> Option<String> {
        let item = ClipboardItem::new_string(text.to_string());
        super::text(&item)
    }

    #[test]
    fn text_stays_as_it_is() {
        assert_eq!(text("ls -l\n").as_deref(), Some("ls -l\n"));
        assert_eq!(text("see file:///tmp").as_deref(), Some("see file:///tmp"));
        assert_eq!(text(""), None);
    }

    #[test]
    fn file_addresses_become_quoted_paths() {
        let copied = "file:///tmp/a.txt\r\nfile:///tmp/l%27%C3%A9t%C3%A9%202.txt\r\n";
        assert_eq!(
            text(copied).as_deref(),
            Some(r"/tmp/a.txt '/tmp/l'\''été 2.txt'")
        );
        assert_eq!(text("file://localhost/etc").as_deref(), Some("/etc"));
        assert_eq!(text("file:///100%").as_deref(), Some("/100%"));
        assert_eq!(
            text("file://server/etc").as_deref(),
            Some("file://server/etc")
        );
    }

    #[test]
    fn only_what_could_run_is_risky() {
        assert!(is_risky("rm -r x\n", false));
        assert!(!is_risky("rm -r x", false));
        assert!(!is_risky("a\nb\n", true));
        assert!(is_risky("a\x1b[201~\nb\n", true));
    }

    #[test]
    fn an_image_is_saved_for_the_user_only() {
        let image = Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]);
        let path = save_image(&image).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        let saved = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((mode & 0o777, saved), (0o600, vec![1, 2, 3]));
    }
}
