use std::{
    fs::File,
    io::{ErrorKind, Write},
    os::fd::{AsRawFd, BorrowedFd, OwnedFd},
};

use calloop::{LoopHandle, PostAction};
use filedescriptor::{FileDescriptor, Pipe};
use strum::IntoEnumIterator;
use wayland_client::{Connection, protocol::wl_data_offer::WlDataOffer};
use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1;

use crate::linux::platform::{PIPE_READ_TIMEOUT, read_fd_with_timeout};
use gpui::{ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat, hash};
use gpui_util::ResultExt as _;
use http_client::Url;

/// Text mime types that we'll offer to other programs.
pub(crate) const TEXT_MIME_TYPES: [&str; 3] =
    ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
pub(crate) const FILE_LIST_MIME_TYPE: &str = "text/uri-list";

/// Text mime types that we'll accept from other programs.
pub(crate) const ALLOWED_TEXT_MIME_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "UTF8_STRING"];

/// HERDR (dinorex): what browsers add to the data of a page. A page can name files of this
/// computer in a list, but it does not have them.
const WEB_MIME_TYPES: [&str; 5] = [
    "text/html",
    "text/x-moz-url",
    "chromium/x-renderer-taint",
    "chromium/x-web-custom-data",
    "application/x-moz-custom-clipdata",
];

/// HERDR (dinorex): the wait for another program. It can run on any thread.
pub(crate) type Reading = Box<dyn FnOnce() -> Option<ClipboardItem> + Send>;

pub(crate) struct Clipboard {
    connection: Connection,
    loop_handle: LoopHandle<'static, ()>,
    self_mime: String,

    // Internal clipboard
    contents: Option<ClipboardItem>,
    primary_contents: Option<ClipboardItem>,

    // External clipboard
    cached_read: Option<ClipboardItem>,
    current_offer: Option<DataOffer<WlDataOffer>>,
    cached_primary_read: Option<ClipboardItem>,
    current_primary_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>,
}

pub(crate) trait ReceiveData {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>);
}

impl ReceiveData for WlDataOffer {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

impl ReceiveData for ZwpPrimarySelectionOfferV1 {
    fn receive_data(&self, mime_type: String, fd: BorrowedFd<'_>) {
        self.receive(mime_type, fd);
    }
}

#[derive(Clone, Debug)]
/// Wrapper for `WlDataOffer` and `ZwpPrimarySelectionOfferV1`, used to help track mime types.
pub(crate) struct DataOffer<T: ReceiveData> {
    pub inner: T,
    mime_types: Vec<String>,
}

impl<T: ReceiveData> DataOffer<T> {
    pub fn new(offer: T) -> Self {
        Self {
            inner: offer,
            mime_types: Vec::new(),
        }
    }

    pub fn add_mime_type(&mut self, mime_type: String) {
        self.mime_types.push(mime_type)
    }

    pub fn has_mime_type(&self, mime_type: &str) -> bool {
        self.mime_types.iter().any(|t| t == mime_type)
    }

    /// Asks the other program to write its data in a pipe.
    pub fn request(&self, connection: &Connection, mime_type: &str) -> FileDescriptor {
        let pipe = Pipe::new().unwrap();
        self.inner.receive_data(mime_type.to_string(), unsafe {
            BorrowedFd::borrow_raw(pipe.write.as_raw_fd())
        });
        let fd = pipe.read;
        drop(pipe.write);

        connection.flush().unwrap();
        fd
    }

    fn read_bytes(&self, connection: &Connection, mime_type: &str) -> Option<Vec<u8>> {
        read_pipe(self.request(connection, mime_type))
    }

    /// HERDR (dinorex): what a drop of this gives: files, then text, then an image.
    pub fn drop_mime_type(&self) -> Option<String> {
        if self.has_mime_type(FILE_LIST_MIME_TYPE) {
            return Some(FILE_LIST_MIME_TYPE.to_string());
        }
        let image = || {
            let mut formats = ImageFormat::iter().map(|format| format.mime_type());
            formats.find(|mime_type| self.has_mime_type(mime_type))
        };
        let text = self.text_mime_type().map(String::as_str);
        text.or_else(image).map(str::to_string)
    }

    fn text_mime_type(&self) -> Option<&String> {
        self.mime_types.iter().find(|&mime_type| {
            ALLOWED_TEXT_MIME_TYPES
                .iter()
                .any(|&allowed| allowed == mime_type)
        })
    }

    /// HERDR (dinorex): whether these are files, as a file manager gives them.
    pub fn gives_files(&self) -> bool {
        let is_web = WEB_MIME_TYPES.iter().any(|web| self.has_mime_type(web));
        self.has_mime_type(FILE_LIST_MIME_TYPE) && !is_web
    }

    /// HERDR (dinorex): asks for the files, or else for the text, or else for an image, without
    /// waiting for them. Files come with their text, for what only takes text.
    pub fn start_reading(&self, connection: &Connection) -> Reading {
        if self.gives_files() {
            let list = self.request(connection, FILE_LIST_MIME_TYPE);
            let text = self.text_mime_type();
            let text = text.map(|mime_type| self.request(connection, mime_type));
            return Box::new(move || {
                let list = read_pipe(list).and_then(|list| String::from_utf8(list).ok());
                let files = list.and_then(|list| listed_files(&list));
                let text = text.and_then(read_pipe).and_then(text_item);
                let files = files.map(ClipboardEntry::ExternalPaths);
                let text = text.into_iter().flat_map(ClipboardItem::into_entries);
                let entries: Vec<_> = files.into_iter().chain(text).collect();
                (!entries.is_empty()).then_some(ClipboardItem { entries })
            });
        }
        if let Some(mime_type) = self.text_mime_type() {
            let fd = self.request(connection, mime_type);
            return Box::new(move || text_item(read_pipe(fd)?));
        }
        for format in ImageFormat::iter() {
            if self.has_mime_type(format.mime_type()) {
                let fd = self.request(connection, format.mime_type());
                return Box::new(move || Some(image_item(format, read_pipe(fd)?)));
            }
        }
        Box::new(|| None)
    }

    fn read_text(&self, connection: &Connection) -> Option<ClipboardItem> {
        text_item(self.read_bytes(connection, self.text_mime_type()?)?)
    }

    fn read_image(&self, connection: &Connection) -> Option<ClipboardItem> {
        for format in ImageFormat::iter() {
            let mime_type = format.mime_type();
            if !self.has_mime_type(mime_type) {
                continue;
            }

            if let Some(bytes) = self.read_bytes(connection, mime_type) {
                return Some(image_item(format, bytes));
            }
        }
        None
    }
}

/// HERDR (dinorex): the files of a `text/uri-list`. `None` when it only has other addresses.
pub(crate) fn listed_files(list: &str) -> Option<ExternalPaths> {
    let lines = list.lines().filter(|line| !line.starts_with('#'));
    let urls = lines.filter_map(|line| Url::parse(line).log_err());
    let paths: Vec<_> = urls.filter_map(|url| url.to_file_path().ok()).collect();
    (!paths.is_empty()).then(|| ExternalPaths(paths.into()))
}

fn read_pipe(fd: FileDescriptor) -> Option<Vec<u8>> {
    match read_fd_with_timeout(fd, PIPE_READ_TIMEOUT) {
        Ok(bytes) => Some(bytes),
        Err(err) => {
            log::error!("error reading clipboard pipe: {err:?}");
            None
        }
    }
}

fn text_item(bytes: Vec<u8>) -> Option<ClipboardItem> {
    let text_content = match String::from_utf8(bytes) {
        Ok(content) => content,
        Err(e) => {
            log::error!("Failed to convert clipboard content to UTF-8: {}", e);
            return None;
        }
    };

    // Normalize the text to unix line endings, otherwise
    // copying from eg: firefox inserts a lot of blank
    // lines, and that is super annoying.
    let result = text_content.replace("\r\n", "\n");
    Some(ClipboardItem::new_string(result))
}

fn image_item(format: ImageFormat, bytes: Vec<u8>) -> ClipboardItem {
    let id = hash(&bytes);
    ClipboardItem {
        entries: vec![ClipboardEntry::Image(Image { format, bytes, id })],
    }
}

impl Clipboard {
    pub fn new(connection: Connection, loop_handle: LoopHandle<'static, ()>) -> Self {
        Self {
            connection,
            loop_handle,
            self_mime: format!("pid/{}", std::process::id()),

            contents: None,
            primary_contents: None,

            cached_read: None,
            current_offer: None,
            cached_primary_read: None,
            current_primary_offer: None,
        }
    }

    pub fn set(&mut self, item: ClipboardItem) {
        self.contents = Some(item);
    }

    pub fn set_primary(&mut self, item: ClipboardItem) {
        self.primary_contents = Some(item);
    }

    pub fn set_offer(&mut self, data_offer: Option<DataOffer<WlDataOffer>>) {
        self.cached_read = None;
        self.current_offer = data_offer;
    }

    pub fn set_primary_offer(&mut self, data_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>) {
        self.cached_primary_read = None;
        self.current_primary_offer = data_offer;
    }

    pub fn self_mime(&self) -> String {
        self.self_mime.clone()
    }

    pub fn send(&self, _mime_type: String, fd: OwnedFd) {
        if let Some(text) = self.contents.as_ref().and_then(|contents| contents.text()) {
            self.send_bytes(fd, text.as_bytes().to_owned());
        }
    }

    pub fn send_primary(&self, _mime_type: String, fd: OwnedFd) {
        if let Some(text) = self
            .primary_contents
            .as_ref()
            .and_then(|contents| contents.text())
        {
            self.send_bytes(fd, text.as_bytes().to_owned());
        }
    }

    pub fn read(&mut self) -> Option<ClipboardItem> {
        let offer = self.current_offer.as_ref()?;
        if let Some(cached) = self.cached_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.contents.clone();
        }

        let item = offer
            .read_text(&self.connection)
            .or_else(|| offer.read_image(&self.connection))?;

        self.cached_read = Some(item.clone());
        Some(item)
    }

    pub fn read_primary(&mut self) -> Option<ClipboardItem> {
        let offer = self.current_primary_offer.as_ref()?;
        if let Some(cached) = self.cached_primary_read.clone() {
            return Some(cached);
        }

        if offer.has_mime_type(&self.self_mime) {
            return self.primary_contents.clone();
        }

        let item = offer
            .read_text(&self.connection)
            .or_else(|| offer.read_image(&self.connection))?;

        self.cached_primary_read = Some(item.clone());
        Some(item)
    }

    /// HERDR (dinorex): as `read`, but the caller chooses where to wait.
    pub fn start_reading(&self) -> Reading {
        let Some(offer) = &self.current_offer else {
            return Box::new(|| None);
        };
        if offer.has_mime_type(&self.self_mime) {
            let own = self.contents.clone();
            return Box::new(move || own);
        }
        // The blocking read keeps only the text.
        match self.cached_read.clone().filter(|_| !offer.gives_files()) {
            Some(cached) => Box::new(move || Some(cached)),
            None => offer.start_reading(&self.connection),
        }
    }

    /// HERDR (dinorex): as `read_primary`, but the caller chooses where to wait.
    pub fn start_reading_primary(&self) -> Reading {
        let Some(offer) = &self.current_primary_offer else {
            return Box::new(|| None);
        };
        if offer.has_mime_type(&self.self_mime) {
            let own = self.primary_contents.clone();
            return Box::new(move || own);
        }
        let cached = self.cached_primary_read.clone();
        match cached.filter(|_| !offer.gives_files()) {
            Some(cached) => Box::new(move || Some(cached)),
            None => offer.start_reading(&self.connection),
        }
    }

    pub fn send_bytes(&self, fd: OwnedFd, bytes: Vec<u8>) {
        let mut written = 0;
        self.loop_handle
            .insert_source(
                calloop::generic::Generic::new(
                    File::from(fd),
                    calloop::Interest::WRITE,
                    calloop::Mode::Level,
                ),
                move |_, file, _| {
                    let file = unsafe { file.get_mut() };
                    loop {
                        match file.write(&bytes[written..]) {
                            Ok(n) if written + n == bytes.len() => {
                                written += n;
                                break Ok(PostAction::Remove);
                            }
                            Ok(n) => written += n,
                            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                                break Ok(PostAction::Continue);
                            }
                            Err(_) => break Ok(PostAction::Remove),
                        }
                    }
                },
            )
            .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nothing;

    impl ReceiveData for Nothing {
        fn receive_data(&self, _: String, _: BorrowedFd<'_>) {}
    }

    fn gives_files(mime_types: &[&str]) -> bool {
        let mut offer = DataOffer::new(Nothing);
        for mime_type in mime_types {
            offer.add_mime_type(mime_type.to_string());
        }
        offer.gives_files()
    }

    #[test]
    fn only_a_file_manager_gives_files() {
        let copied = ["x-special/gnome-copied-files", "text/uri-list", "UTF8_STRING"];
        assert!(gives_files(&copied));
        assert!(gives_files(&["text/uri-list"]));
        // A program that writes the clipboard through its terminal has only text.
        assert!(!gives_files(&["text/plain;charset=utf-8", "UTF8_STRING"]));
        for web in WEB_MIME_TYPES {
            assert!(!gives_files(&["text/uri-list", web]), "{web}");
        }
    }

    #[test]
    fn a_list_of_files_is_read() {
        let list = "# a comment\r\nfile:///tmp/a.txt\r\nfile:///tmp/l%27%C3%A9t%C3%A9%202\r\n";
        let files = listed_files(list).unwrap();
        let paths: Vec<_> = files.paths().iter().map(|path| path.to_str()).collect();
        assert_eq!(paths, [Some("/tmp/a.txt"), Some("/tmp/l'été 2")]);
        assert_eq!(listed_files("https://example.com/\r\n"), None);
        assert_eq!(listed_files("file://elsewhere/etc/hosts"), None);
    }
}
