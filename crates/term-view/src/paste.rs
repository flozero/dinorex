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

/// Text is never files, whatever it says: any program can write it.
fn read(item: &ClipboardItem) -> Option<Pasted<'_>> {
    let mut image = None;
    for entry in item.entries() {
        match entry {
            ClipboardEntry::String(text) if !text.text().is_empty() => {
                return Some(Pasted::Text(text.text().clone()));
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
    use gpui::ExternalPaths;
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
    fn only_a_list_of_files_gives_files() {
        let addresses = "file:///tmp/a.txt\nfile:///tmp/b.txt";
        let item = ClipboardItem::new_string(addresses.into());
        assert_eq!(files(&item), None);
        assert_eq!(text(addresses).as_deref(), Some(addresses));

        // What a file manager copies has a text too.
        let paths = vec!["/tmp/a.txt".into(), "/tmp/l'été 2.txt".into()];
        let paths = ClipboardEntry::ExternalPaths(ExternalPaths(paths.into()));
        let item = ClipboardItem {
            entries: vec![paths, ClipboardEntry::from(addresses.to_owned())],
        };
        assert_eq!(files(&item).map(|files| files.len()), Some(2));
        let quoted = r"/tmp/a.txt '/tmp/l'\''été 2.txt'";
        assert_eq!(super::text(&item).as_deref(), Some(quoted));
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
