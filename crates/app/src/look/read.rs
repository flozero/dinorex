//! What a file holds, to be shown without the app that opens it. The file can come from anyone:
//! nothing in it is run, and its size is limited everywhere.

use crate::files::size;
use gpui::{ImageFormat, RenderImage, SharedString, SvgRenderer};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Arc;

/// The largest file that is read whole, for a picture.
pub const LARGEST: u64 = 64 * 1024 * 1024;
/// How much of a text is shown.
const TEXT: usize = 1024 * 1024;
const LINES: usize = 20_000;
const LINE: usize = 1000;
const NAMES: usize = 1000;
/// The memory that a decoded picture can take.
const DECODED: u64 = 512 * 1024 * 1024;
/// The longest side of a texture, in pixels.
const SIDE: u32 = 4096;

pub enum Holds {
    Picture {
        data: Arc<RenderImage>,
        width: f32,
        height: f32,
    },
    Text(Arc<[SharedString]>),
    Folder(Arc<[Entry]>),
    /// Only its name can be shown.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: SharedString,
    pub is_folder: bool,
}

pub struct Contents {
    pub holds: Holds,
    /// Such as `PNG Image · 1920 × 1080 · 1.2 MB`.
    pub about: SharedString,
}

/// Reads a file or a folder of this computer. It takes time: not on the thread that draws.
pub fn of_path(path: &Path, svg: SvgRenderer) -> Result<Contents, String> {
    let said = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::NotFound => "It is not there any more.".to_owned(),
        std::io::ErrorKind::PermissionDenied => "You are not allowed to read it.".to_owned(),
        _ => format!("It cannot be read: {error}."),
    };
    let metadata = std::fs::metadata(path).map_err(said)?;
    if metadata.is_dir() {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(path).map_err(said)?.flatten() {
            names.push(Entry {
                name: entry.file_name().to_string_lossy().into_owned().into(),
                is_folder: entry.path().is_dir(),
            });
        }
        return Ok(of_folder(names));
    }
    // Reading a pipe or a device can wait forever.
    if !metadata.is_file() {
        return Ok(Contents {
            holds: Holds::Other,
            about: "Not a File".into(),
        });
    }
    let length = metadata.len();
    let mut bytes = Vec::new();
    let mut file = File::open(path).map_err(said)?.take(LARGEST);
    file.by_ref()
        .take(TEXT as u64)
        .read_to_end(&mut bytes)
        .map_err(said)?;
    if picture_format(&bytes, path).is_some() {
        file.read_to_end(&mut bytes).map_err(said)?;
    }
    Ok(of_bytes(path, bytes, length, svg))
}

/// `length`: the size of the file, when `bytes` is only its start.
pub fn of_bytes(path: &Path, bytes: Vec<u8>, length: u64, svg: SvgRenderer) -> Contents {
    let is_whole = bytes.len() as u64 == length;
    if let Some(format) = picture_format(&bytes, path).filter(|_| is_whole)
        && let Some(picture) = picture(format, &bytes, svg)
    {
        return picture;
    }
    if let Some((lines, is_cut)) = text(&bytes) {
        let count = match lines.len() {
            1 => "1 Line".to_owned(),
            count => format!("{count} Lines"),
        };
        let start = if is_cut || !is_whole {
            "The First "
        } else {
            ""
        };
        return Contents {
            holds: Holds::Text(lines.into()),
            about: format!("{start}{count} · {}", size(length)).into(),
        };
    }
    Contents {
        holds: Holds::Other,
        about: format!("{} · {}", kind(&bytes, path), size(length)).into(),
    }
}

pub fn of_folder(mut names: Vec<Entry>) -> Contents {
    names.sort_by_cached_key(|entry| (!entry.is_folder, entry.name.to_lowercase()));
    let count = names.len();
    names.truncate(NAMES);
    let about = match count {
        0 => "Empty Folder".to_owned(),
        1 => "Folder · 1 Item".to_owned(),
        _ => format!("Folder · {count} Items"),
    };
    Contents {
        holds: Holds::Folder(names.into()),
        about: about.into(),
    }
}

fn extension(path: &Path) -> String {
    let extension = path.extension().unwrap_or_default();
    extension.to_string_lossy().to_lowercase()
}

/// The start of the file says what it is. Only an SVG has to say it in its name.
fn picture_format(bytes: &[u8], path: &Path) -> Option<ImageFormat> {
    if extension(path) == "svg" {
        return Some(ImageFormat::Svg);
    }
    Some(match image::guess_format(bytes).ok()? {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        image::ImageFormat::Tiff => ImageFormat::Tiff,
        image::ImageFormat::Ico => ImageFormat::Ico,
        _ => return None,
    })
}

fn picture(format: ImageFormat, bytes: &[u8], svg: SvgRenderer) -> Option<Contents> {
    let (name, data, width, height) = match format {
        ImageFormat::Svg => {
            let (data, width, height) = drawing(bytes, svg)?;
            ("SVG Image", data, width, height)
        }
        format => {
            let image = decode(bytes)?;
            let (width, height) = (image.width() as f32, image.height() as f32);
            (picture_name(format), texture(image), width, height)
        }
    };
    let length = size(bytes.len() as u64);
    Some(Contents {
        holds: Holds::Picture {
            data,
            width,
            height,
        },
        about: format!("{name} · {width:.0} × {height:.0} · {length}").into(),
    })
}

fn picture_name(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "PNG Image",
        ImageFormat::Jpeg => "JPEG Image",
        ImageFormat::Gif => "GIF Image",
        ImageFormat::Webp => "WebP Image",
        ImageFormat::Bmp => "BMP Image",
        ImageFormat::Tiff => "TIFF Image",
        ImageFormat::Ico => "Icon",
        _ => "Image",
    }
}

/// The first picture of the file, the right way up.
fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    // A small file can say that it is huge.
    let mut limits = Limits::default();
    limits.max_alloc = Some(DECODED);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let way_up = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(way_up);
    Some(image)
}

fn texture(image: DynamicImage) -> Arc<RenderImage> {
    let image = match image.width().max(image.height()) > SIDE {
        true => image.thumbnail(SIDE, SIDE),
        false => image,
    };
    let mut pixels = image.into_rgba8();
    // The window wants blue first.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

/// Draws an SVG so that it is sharp on a large screen.
fn drawing(bytes: &[u8], svg: SvgRenderer) -> Option<(Arc<RenderImage>, f32, f32)> {
    const SHARP: f32 = 2048.;
    let text = std::str::from_utf8(bytes).ok()?;
    if asks_for_files(text) {
        return None;
    }
    let options = usvg::Options::default();
    let size = usvg::Tree::from_str(text, &options).ok()?.size();
    let scale = SHARP / size.width().max(size.height());
    let data = svg.render_single_frame(bytes, scale).ok()?;
    Some((data, size.width(), size.height()))
}

/// Whether an SVG has a link to anything outside of it: drawing it would read that.
fn asks_for_files(svg: &str) -> bool {
    svg.split("href").skip(1).any(|after| {
        let Some(value) = after.trim_start().strip_prefix('=') else {
            return false;
        };
        let value = value.trim_start().trim_start_matches(['"', '\'']);
        !value.starts_with('#') && !value.starts_with("data:")
    })
}

/// The lines of a text, and whether some are left out. `None` when it is not a text.
fn text(bytes: &[u8]) -> Option<(Vec<SharedString>, bool)> {
    let bytes = &bytes[..bytes.len().min(TEXT)];
    if bytes.contains(&0) {
        return None;
    }
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.into(),
        // The end can be in the middle of a letter.
        Err(error) if error.valid_up_to() + 4 > bytes.len() => {
            String::from_utf8_lossy(&bytes[..error.valid_up_to()])
        }
        Err(_) if looks_like_latin(bytes) => bytes.iter().map(|byte| char::from(*byte)).collect(),
        Err(_) => return None,
    };
    let mut lines: Vec<SharedString> = Vec::new();
    let mut all = text.lines();
    for line in all.by_ref().take(LINES) {
        let line = line.replace('\t', "    ");
        let line = line.chars().take(LINE);
        let visible = line.map(|letter| if letter.is_control() { ' ' } else { letter });
        lines.push(visible.collect::<String>().into());
    }
    Some((lines, all.next().is_some()))
}

/// An old text file has few letters out of ASCII, and no control character.
fn looks_like_latin(bytes: &[u8]) -> bool {
    let is_control = |byte: &&u8| byte.is_ascii_control() && !byte.is_ascii_whitespace();
    let above = bytes.iter().filter(|byte| !byte.is_ascii()).count();
    bytes.iter().filter(is_control).count() == 0 && above * 4 < bytes.len()
}

fn kind(bytes: &[u8], path: &Path) -> &'static str {
    let starts = |mark: &[u8]| bytes.starts_with(mark);
    if starts(b"%PDF") {
        return "PDF Document";
    }
    if starts(b"\x7fELF") || starts(b"MZ") {
        return "Program";
    }
    match &*extension(path) {
        "zip" | "gz" | "xz" | "zst" | "bz2" | "tar" | "7z" | "rar" => "Archive",
        "mp4" | "mkv" | "webm" | "mov" | "avi" => "Video",
        "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" => "Sound",
        "ttf" | "otf" | "woff" | "woff2" => "Font",
        "odt" | "docx" | "ods" | "xlsx" | "odp" | "pptx" => "Document",
        _ => "File",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(name: &str, bytes: &[u8]) -> Contents {
        let svg = SvgRenderer::new(Arc::new(()));
        of_bytes(Path::new(name), bytes.to_vec(), bytes.len() as u64, svg)
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        let image = DynamicImage::new_rgb8(width, height);
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn a_picture_is_known_by_what_it_holds() {
        let seen = look("photo.txt", &png(300, 200));
        assert!(seen.about.starts_with("PNG Image · 300 × 200 · "));
        let Holds::Picture { width, height, .. } = seen.holds else {
            panic!("no picture");
        };
        assert_eq!((width, height), (300., 200.));
        // It says that it is a picture, and is not one.
        let broken = look("photo.png", b"\x89PNG\r\n\x1a\n\0\0");
        assert!(matches!(broken.holds, Holds::Other));
    }

    #[test]
    fn a_large_picture_becomes_small_enough_for_a_texture() {
        let Holds::Picture { data, width, .. } = look("a.png", &png(9000, 10)).holds else {
            panic!("no picture");
        };
        assert_eq!(width, 9000.);
        assert_eq!(data.size(0).width.0, SIDE as i32);
    }

    #[test]
    fn text_is_shown_and_the_rest_is_not() {
        let seen = look("a.rs", b"fn main() {\n\tone\x1b[31m\n}\n");
        assert_eq!(seen.about, "3 Lines · 24 bytes");
        let Holds::Text(lines) = seen.holds else {
            panic!("no text");
        };
        assert_eq!(&lines[..], ["fn main() {", "    one [31m", "}"]);
        assert!(matches!(look("a", b"a\0b").holds, Holds::Other));
        assert!(matches!(
            look("old.txt", b"caf\xe9 noir").holds,
            Holds::Text(_)
        ));
        assert_eq!(look("a.pdf", b"%PDF-1.7\0").about, "PDF Document · 9 bytes");
    }

    #[test]
    fn an_svg_reads_no_other_file() {
        let svg = |inside: &str| {
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
                 width=\"40\" height=\"20\">{inside}</svg>"
            )
        };
        let is_drawn = |inside: &str| {
            let seen = look("a.svg", svg(inside).as_bytes());
            matches!(seen.holds, Holds::Picture { .. })
        };
        assert!(is_drawn(
            "<rect width=\"10\" height=\"10\" id=\"a\"/><use href=\"#a\"/>"
        ));
        for link in [
            "/dev/zero",
            "file:///etc/passwd",
            "../a.png",
            "&#47;dev/zero",
        ] {
            assert!(!is_drawn(&format!("<image href=\"{link}\"/>")), "{link}");
            assert!(
                !is_drawn(&format!("<image xlink:href = '{link}'/>")),
                "{link}"
            );
        }
    }

    #[test]
    fn folders_come_first() {
        let entry = |name: &str, is_folder| Entry {
            name: name.to_owned().into(),
            is_folder,
        };
        let seen = of_folder(vec![entry("b", false), entry("a", false), entry("z", true)]);
        assert_eq!(seen.about, "Folder · 3 Items");
        let Holds::Folder(names) = seen.holds else {
            panic!("no folder");
        };
        assert_eq!(names[0], entry("z", true));
        assert_eq!(names[1], entry("a", false));
    }
}
