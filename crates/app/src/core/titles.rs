//! What a pane is called: the name someone gave it, else what runs in it and where.

use super::kinds;
use super::programs::{self, Known, SHELL, UNKNOWN};
use crate::untrusted;
use dinorex_ui::Tile;
use gpui::SharedString;
use rex_client::{Block, BlockId, BlockStatus, Catalog, SHELL_FLAVOR, State};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Title {
    pub text: SharedString,
    /// The folder, shown quieter after the text.
    pub folder: Option<SharedString>,
}

impl Title {
    fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            folder: None,
        }
    }

    /// Without what could hide or change the rest: a program can choose it.
    pub fn clean(&self) -> Self {
        const MOST: usize = 80;
        let clean = |text: &SharedString| untrusted::clean(text, MOST).into();
        Self {
            text: clean(&self.text),
            folder: self.folder.as_ref().map(clean),
        }
    }

    /// The title in one piece, to search or to give to the desktop.
    pub fn plain(&self) -> String {
        match &self.folder {
            Some(folder) => format!("{} {folder}", self.text),
            None => self.text.to_string(),
        }
    }
}

/// Shells set a title too, often the user, the machine and the folder, and it stays there while
/// a program runs. This remembers the shell's title of each pane, to tell it from a program's.
#[derive(Default)]
pub struct ShellTitles {
    of_blocks: HashMap<BlockId, String>,
    /// The user wants to see them.
    pub are_shown: bool,
}

impl ShellTitles {
    pub fn new(are_shown: bool) -> Self {
        Self {
            are_shown,
            ..Self::default()
        }
    }

    pub fn update(&mut self, state: &State) {
        self.of_blocks
            .retain(|block, _| state.blocks.contains_key(block));
        for (block, status) in &state.blocks {
            let shell = status.process.as_ref().is_some_and(programs::is_shell);
            if shell && self.of_blocks.get(block) != Some(&status.title) {
                self.of_blocks.insert(block.clone(), status.title.clone());
            }
        }
    }

    /// Whether the title of the block is one to show.
    fn takes(&self, block: &BlockId, status: &BlockStatus) -> bool {
        let is_shown = self.are_shown && !status.title.trim().is_empty();
        is_shown || self.is_from_program(block, status)
    }

    fn is_from_program(&self, block: &BlockId, status: &BlockStatus) -> bool {
        let title = status.title.trim();
        let in_shell = status.process.as_ref().is_none_or(programs::is_shell);
        !title.is_empty()
            && !in_shell
            && self.of_blocks.get(block) != Some(&status.title)
            && !looks_like_a_prompt(title)
    }
}

/// `user@machine:folder`, for a shell that was already covered when the app started.
fn looks_like_a_prompt(title: &str) -> bool {
    let Some((user, place)) = title.split_once('@') else {
        return false;
    };
    let machine = place.split(':').next().unwrap_or_default();
    place.contains(':') && !user.contains(' ') && !machine.contains(' ')
}

pub fn title(
    block: &Block,
    status: &BlockStatus,
    catalog: &Catalog,
    shells: &ShellTitles,
    home: &str,
) -> Title {
    if let Some(name) = custom_name(block) {
        return Title::new(name.to_owned());
    }
    if is_drawn_by_the_server(block, status) {
        return drawn_title(block, status, catalog, home);
    }
    let process = status.process.as_ref();
    let user = process.and_then(|process| process.other_user());
    let with_user = |name: String| match user {
        Some(user) => format!("{name} ({user})"),
        None => name,
    };
    if shells.takes(&block.id, status) {
        return Title::new(with_user(status.title.trim().to_owned()));
    }
    let name = program_name(status).unwrap_or_else(|| block.label.clone());
    Title {
        text: with_user(name).into(),
        folder: folder(status).map(|path| short_path(&path, home).into()),
    }
}

/// A file browser or a plugin has no program of its own.
fn is_drawn_by_the_server(block: &Block, status: &BlockStatus) -> bool {
    block.flavor != SHELL_FLAVOR && status.process.is_none()
}

/// What the block says it shows, else its kind and its folder.
fn drawn_title(block: &Block, status: &BlockStatus, catalog: &Catalog, home: &str) -> Title {
    let folder = folder(status);
    let said = status.title.trim();
    if !said.is_empty() && folder.as_deref() != Some(said) {
        return Title::new(short_path(said, home));
    }
    Title {
        text: kinds::title(block, catalog),
        folder: folder.map(|path| short_path(&path, home).into()),
    }
}

/// A block starts with the last word of its flavor as a label.
fn custom_name(block: &Block) -> Option<&str> {
    let default = block.flavor.rsplit('.').next().unwrap_or_default();
    (!block.label.is_empty() && block.label != default).then_some(&block.label)
}

pub fn tile(block: &Block, status: &BlockStatus, catalog: &Catalog) -> Tile {
    if is_drawn_by_the_server(block, status) {
        return kinds::tile(&block.flavor, catalog);
    }
    let in_shell = status.process.as_ref().map(programs::is_shell);
    match program(status).0 {
        Some(known) => known.tile,
        None if in_shell.unwrap_or(block.flavor == SHELL_FLAVOR) => SHELL,
        None => UNKNOWN,
    }
}

/// What runs in the block. What the program says about itself comes first.
fn program(status: &BlockStatus) -> (Option<Known>, Option<String>) {
    let said = status
        .programs
        .iter()
        .find_map(|record| record.effective_app.as_deref().or(record.app.as_deref()))
        .filter(|app| !app.is_empty());
    if let Some(app) = said {
        return (programs::find(app), Some(app.to_owned()));
    }
    match &status.process {
        Some(process) => {
            let (name, known) = programs::identify(process);
            (known, Some(name).filter(|name| !name.is_empty()))
        }
        None => (None, None),
    }
}

/// The name of the program in the block. `None` when nothing says it.
pub fn program_name(status: &BlockStatus) -> Option<String> {
    let (known, command) = program(status);
    let name = known.and_then(|known| known.name.map(str::to_owned));
    name.or(command)
}

/// Where the block is: the folder its shell reported, else the one of its process.
pub fn folder(status: &BlockStatus) -> Option<String> {
    let reported = status.pwd.as_deref().filter(|pwd| !pwd.is_empty());
    match reported {
        Some(pwd) => Some(from_url(pwd)),
        None => status.process.as_ref()?.cwd.clone(),
    }
}

/// `file://machine/my%20folder` is `/my folder`.
fn from_url(pwd: &str) -> String {
    let Some(rest) = pwd.strip_prefix("file://") else {
        return pwd.to_owned();
    };
    let path = rest.find('/').map_or("/", |start| &rest[start..]);
    let mut bytes = Vec::with_capacity(path.len());
    let mut left = path.as_bytes();
    while let [first, rest @ ..] = left {
        let code = match (first, rest) {
            (b'%', [high, low, ..]) => hex(*high).zip(hex(*low)),
            _ => None,
        };
        match code {
            Some((high, low)) => {
                bytes.push(high * 16 + low);
                left = &rest[2..];
            }
            None => {
                bytes.push(*first);
                left = rest;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn hex(digit: u8) -> Option<u8> {
    char::from(digit).to_digit(16).map(|value| value as u8)
}

pub fn short_path(path: &str, home: &str) -> String {
    match path.strip_prefix(home) {
        Some("") if !home.is_empty() => "~".to_owned(),
        Some(rest) if !home.is_empty() && rest.starts_with('/') => format!("~{rest}"),
        _ => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rex_client::Process;

    const HOME: &str = "/home/me";

    #[test]
    fn a_clean_title_is_one_short_line() {
        let title = Title {
            text: format!("exe.\u{202e}gpj\n{}", "x".repeat(200)).into(),
            folder: Some("~/a\tb".into()),
        };
        let clean = title.clean();
        assert!(clean.text.starts_with("exe.gpj xxx") && clean.text.len() < 90);
        assert_eq!(clean.folder.unwrap(), "~/a b");
    }

    fn block(label: &str) -> Block {
        Block {
            id: BlockId::new("one"),
            label: label.into(),
            creator: String::new(),
            flavor: SHELL_FLAVOR.into(),
            host_id: None,
            host: None,
            owner: None,
            availability: None,
            ui: None,
            drag: false,
            drop: Vec::new(),
        }
    }

    fn running(command: &str, title: &str) -> BlockStatus {
        BlockStatus {
            title: title.into(),
            pwd: Some("file://pc/home/me/my%20app".into()),
            process: Some(Process {
                pid: 1,
                name: command.into(),
                path: None,
                argv0: None,
                script: None,
                cwd: None,
                user_id: None,
                user: None,
            }),
            ..Default::default()
        }
    }

    fn state(status: BlockStatus) -> State {
        let mut state = State::default();
        state.blocks.insert(BlockId::new("one"), status.into());
        state
    }

    fn plain(block: &Block, status: &BlockStatus, shells: &ShellTitles) -> String {
        title(block, status, &Catalog::default(), shells, HOME).plain()
    }

    #[test]
    fn a_shell_shows_its_name_and_folder() {
        let status = running("bash", "me@pc: ~/my app");
        let shown = plain(&block("shell"), &status, &ShellTitles::default());
        assert_eq!(shown, "bash ~/my app");
    }

    #[test]
    fn a_custom_name_wins() {
        let status = running("nvim", "main.rs");
        let shown = plain(&block("editor"), &status, &ShellTitles::default());
        assert_eq!(shown, "editor");
    }

    #[test]
    fn the_title_of_the_shell_is_not_the_one_of_the_program() {
        let mut shells = ShellTitles::default();
        shells.update(&state(running("bash", "in my app")));
        let label = block("shell");
        assert_eq!(
            plain(&label, &running("nvim", "in my app"), &shells),
            "Neovim ~/my app"
        );
        assert_eq!(
            plain(&label, &running("nvim", "main.rs"), &shells),
            "main.rs"
        );
    }

    #[test]
    fn the_title_of_a_shell_shows_when_the_user_wants_it() {
        let shells = ShellTitles::new(true);
        let label = block("shell");
        let shown = |title| plain(&label, &running("bash", title), &shells);
        assert_eq!(shown("me@pc: ~/my app"), "me@pc: ~/my app");
        assert_eq!(shown(" "), "bash ~/my app");
    }

    #[test]
    fn another_user_shows_after_the_name() {
        let mut status = running("nvim", "");
        let process = status.process.as_mut().unwrap();
        (process.user_id, process.user) = (Some(u32::MAX), Some("root".into()));
        let shown = plain(&block("shell"), &status, &ShellTitles::default());
        assert_eq!(shown, "Neovim (root) ~/my app");
        assert_eq!(
            plain(&block("notes"), &status, &ShellTitles::default()),
            "notes"
        );
    }

    #[test]
    fn a_block_without_program_shows_its_kind_or_what_it_says() {
        let browser = Block {
            flavor: "com.superlogical.fs.browser".into(),
            ..block("browser")
        };
        let mut status = BlockStatus {
            title: "/home/me/my app".into(),
            pwd: Some("file://pc/home/me/my%20app".into()),
            ..Default::default()
        };
        let shells = ShellTitles::default();
        assert_eq!(plain(&browser, &status, &shells), "Files ~/my app");
        status.title = "/home/me/notes.txt".into();
        assert_eq!(plain(&browser, &status, &shells), "~/notes.txt");
    }

    #[test]
    fn a_prompt_is_recognized_without_history() {
        assert!(looks_like_a_prompt("me@pc:~/src"));
        assert!(!looks_like_a_prompt("mail to me@pc.org"));
        assert!(!looks_like_a_prompt("Editing main.rs: 3 changes"));
    }

    #[test]
    fn paths_are_short_only_inside_home() {
        assert_eq!(short_path("/home/me", HOME), "~");
        assert_eq!(short_path("/home/me/src", HOME), "~/src");
        assert_eq!(short_path("/home/melanie", HOME), "/home/melanie");
        assert_eq!(short_path("/srv", ""), "/srv");
    }

    #[test]
    fn broken_urls_do_not_lose_text() {
        assert_eq!(from_url("file://pc/a%2"), "/a%2");
        assert_eq!(from_url("file://pc/100%zz"), "/100%zz");
        assert_eq!(from_url("/plain"), "/plain");
    }
}
