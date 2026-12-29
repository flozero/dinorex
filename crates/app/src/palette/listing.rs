//! The files and folders that the server lists for a typed path. The disk of this computer is
//! never read: the pane can be anywhere.

use crate::core::Core;
use crate::failure;
use dinorex_ui::picker::Item;
use gpui::{AppContext, Context, Entity, Task};
use rex_client::{BlockId, SessionId};
use serde::{Deserialize, Deserializer};
use serde_json::json;

const METHOD: &str = "list_dir";
pub const HIDDEN: &str = "The path has hidden characters.";

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Entry {
    pub name: String,
    /// Not a folder.
    #[serde(default)]
    pub file: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Ok,
    Missing,
    NotDir,
    #[serde(other)]
    Denied,
}

/// What the server says of a folder.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Answer {
    /// Without `~`, `..` or links to follow.
    path: String,
    home: String,
    status: Status,
    #[serde(deserialize_with = "or_default")]
    entries: Vec<Entry>,
    /// There are more entries than the server gives at once.
    truncated: bool,
}

fn or_default<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Entry>, D::Error> {
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

/// What was asked: the folder as it is written, and how the names must start.
#[derive(Clone, Debug, Default, PartialEq)]
struct Question {
    folder: String,
    prefix: String,
}

pub struct Listing {
    core: Entity<Core>,
    session: SessionId,
    block: BlockId,
    with_files: bool,
    typed: Typed,
    asked: Question,
    /// The answer to `asked`. `None` while it is on its way.
    answer: Option<Answer>,
    /// The folders that are too large to be listed at once.
    large: Vec<String>,
    problem: Option<String>,
    asking: Option<Task<()>>,
}

/// A path that is being typed: the folder, up to the last `/`, and the start of a name in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typed {
    pub folder: String,
    pub name: String,
}

impl Typed {
    pub fn new(path: &str) -> Self {
        let (folder, name) = match path.rfind('/') {
            Some(end) => path.split_at(end + 1),
            None => ("", path),
        };
        match name {
            // They are folders, not the start of a name.
            "~" if folder.is_empty() => Self::in_folder("~/".to_owned()),
            ".." => Self::in_folder(format!("{path}/")),
            _ => Self {
                folder: folder.to_owned(),
                name: name.to_owned(),
            },
        }
    }

    fn in_folder(folder: String) -> Self {
        Self {
            folder,
            name: String::new(),
        }
    }
}

impl Listing {
    pub fn new(
        core: &Entity<Core>,
        session: SessionId,
        block: BlockId,
        with_files: bool,
        path: &str,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            core: core.clone(),
            session,
            block,
            with_files,
            typed: Typed::new(path),
            asked: Question::default(),
            answer: None,
            large: Vec::new(),
            problem: None,
            asking: None,
        };
        this.ask(cx);
        this
    }

    /// Follows the typed path. What is known already is not asked again.
    pub fn look(&mut self, path: &str, cx: &mut Context<Self>) {
        self.typed = Typed::new(path);
        if self.asked != self.question() {
            self.ask(cx);
        }
        cx.notify();
    }

    fn question(&self) -> Question {
        let Typed { folder, name } = &self.typed;
        let known = &self.asked;
        let is_whole = self.answer.as_ref().is_none_or(|answer| !answer.truncated);
        if known.folder == *folder && name.starts_with(&known.prefix) && is_whole {
            return known.clone();
        }
        let prefix = match self.large.contains(folder) {
            true => name.clone(),
            false => String::new(),
        };
        Question {
            folder: folder.clone(),
            prefix,
        }
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        let question = self.question();
        if question.folder != self.asked.folder {
            self.answer = None;
        }
        self.problem = None;
        let rex = self.core.read(cx).rex();
        let args = json!({
            "path": question.folder, "prefix": question.prefix, "files": self.with_files,
        });
        let answer = rex.call_block(&self.session, &self.block, METHOD, args);
        // A large folder takes a moment to read and to sort.
        let answer = cx.background_spawn(async move {
            let answer = answer.await.map_err(failure::sentence)?;
            let answer = serde_json::from_value::<Answer>(answer);
            let mut answer = answer.map_err(failure::sentence)?;
            answer
                .entries
                .sort_by_cached_key(|entry| (entry.name.to_lowercase(), entry.name.clone()));
            Ok(answer)
        });
        self.asked = question;
        self.asking = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await;
            // It fails only when the list has closed.
            let _ = this.update(cx, |this, cx| this.take(answer, cx));
        }));
    }

    fn take(&mut self, answer: Result<Answer, String>, cx: &mut Context<Self>) {
        self.asking = None;
        match answer {
            Ok(answer) => {
                if answer.truncated && !self.large.contains(&self.asked.folder) {
                    self.large.push(self.asked.folder.clone());
                }
                self.answer = Some(answer);
            }
            Err(problem) => {
                self.answer = Some(Answer::default());
                self.problem = Some(problem);
            }
        }
        // The first answer can say that the folder is a large one.
        if self.asked != self.question() {
            self.ask(cx);
        }
        cx.notify();
    }

    pub fn is_loading(&self) -> bool {
        self.asking.is_some()
    }

    pub fn typed(&self) -> &Typed {
        &self.typed
    }

    /// The whole path of the folder. `None` when it is not a folder that can be read.
    pub fn folder(&self) -> Option<&str> {
        let answer = self.answer.as_ref()?;
        (answer.status == Status::Ok && !answer.path.is_empty()).then_some(&answer.path)
    }

    /// A path of this computer, with `~` for the home folder.
    pub fn short(&self, path: &str) -> String {
        let home = self.answer.as_ref().map_or("", |answer| &answer.home);
        crate::core::short_path(path, home)
    }

    /// Whether the folder has such a name in its path, as it is written or as it is.
    pub fn is_in_deceptive(&self) -> bool {
        is_deceptive(&self.typed.folder) || self.folder().is_some_and(is_deceptive)
    }

    /// Why there is nothing to show.
    pub fn problem(&self) -> String {
        if let Some(problem) = &self.problem {
            return problem.clone();
        }
        let status = self.answer.as_ref().map(|answer| answer.status);
        let says = match status {
            Some(Status::Missing) => "There is no such folder.",
            Some(Status::NotDir) => "It is a file.",
            Some(Status::Denied) => "The folder cannot be read.",
            Some(Status::Ok) | None => "Nothing starts like this.",
        };
        says.to_owned()
    }

    /// What goes on with the typed name. The names that start with it come first.
    pub fn found(&self) -> Vec<&Entry> {
        let entries = self.answer.iter().flat_map(|answer| &answer.entries);
        found(entries, &self.typed.name)
    }
}

/// Makes an item that cannot be chosen, when its path could hide what it does.
pub fn checked(item: Item, is_deceptive: bool) -> Item {
    match is_deceptive {
        true => item.disabled(HIDDEN),
        false => item,
    }
}

fn found<'a>(entries: impl Iterator<Item = &'a Entry>, name: &str) -> Vec<&'a Entry> {
    let typed = name.to_lowercase();
    let shows_hidden = name.starts_with('.');
    let (mut starts, mut contains) = (Vec::new(), Vec::new());
    for entry in entries {
        if entry.name.starts_with('.') && !shows_hidden {
            continue;
        }
        let name = entry.name.to_lowercase();
        if name.starts_with(&typed) {
            starts.push(entry);
        } else if name.contains(&typed) {
            contains.push(entry);
        }
    }
    starts.extend(contains);
    starts
}

/// Whether a name could hide what it does: with a new line, or letters that change the order of
/// the others.
pub fn is_deceptive(name: &str) -> bool {
    let is_hidden = |letter: char| {
        matches!(letter, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    name.chars()
        .any(|letter| letter.is_control() || is_hidden(letter))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_a_folder_and_the_start_of_a_name() {
        let typed = |path| {
            let Typed { folder, name } = Typed::new(path);
            (folder, name)
        };
        let is = |folder: &str, name: &str| (folder.to_owned(), name.to_owned());
        assert_eq!(typed("src/ma"), is("src/", "ma"));
        assert_eq!(typed("/"), is("/", ""));
        assert_eq!(typed("~"), is("~/", ""));
        assert_eq!(typed("a/.."), is("a/../", ""));
        assert_eq!(typed(""), is("", ""));
    }

    #[test]
    fn names_that_start_with_the_text_come_first() {
        let entry = |name: &str| Entry {
            name: name.to_owned(),
            file: false,
        };
        let entries = [".git", "Docs", "my-docs", "src"].map(entry);
        let names = |typed| {
            let found = found(entries.iter(), typed).into_iter();
            found.map(|entry| &*entry.name).collect::<Vec<_>>()
        };
        assert_eq!(names("do"), ["Docs", "my-docs"]);
        assert_eq!(names(""), ["Docs", "my-docs", "src"]);
        assert_eq!(names("."), [".git"]);
    }

    #[test]
    fn hidden_characters_are_seen() {
        assert!(is_deceptive("a\nrm -r b"));
        assert!(is_deceptive("photo\u{202e}gpj.sh"));
        assert!(!is_deceptive("été 東京.txt"));
    }

    #[test]
    fn answers_of_the_server_are_read() {
        let answer = serde_json::json!({
            "path": "/tmp", "home": "/home/me", "status": "denied", "entries": null,
            "truncated": false,
        });
        let answer: Answer = serde_json::from_value(answer).unwrap();
        assert_eq!((answer.status, answer.entries.len()), (Status::Denied, 0));
    }
}
