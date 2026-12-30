//! Shortcuts: what each key does.
//!
//! The app gives its actions and its default shortcuts to the server, which merges them with
//! `init.lua` and with the file of the app. [`Shortcuts`] keeps the result, and asks again when
//! something has changed. Before the first answer, and with a server too old to merge, the
//! defaults and the file of the app are used.
//!
//! - `defaults.rs`: the default shortcuts.
//! - `mac.rs`: what the Command key of a Mac means here.
//! - `own_file.rs`: the file of the app.
//! - `merged.rs`: the result.
//! - `press.rs` and `engine.rs`: from a key of the keyboard to a shortcut.
//!
//! The recorder of shortcuts uses [`Shortcuts::set`], [`Shortcuts::remove`] and
//! [`Shortcuts::reset`].

mod defaults;
mod engine;
mod key;
mod lua;
mod mac;
mod merged;
mod own_file;
mod press;
mod server_key;

pub use engine::{Keys, Situation, Step};
pub use key::{Key, Mods, Name, readable as readable_keys};
#[cfg(test)]
pub use merged::binding;
pub use merged::{Binding, DEFAULT, Keymap, Mode, SETTINGS};
pub use own_file::path as own_path;
pub use press::Press;

use crate::actions::{self, Call};
use crate::core::Core;
use crate::untrusted::clean;
use dinorex_ui::{Notice, NoticeKind};
use futures::StreamExt;
use gpui::{App, AppContext, Context, Entity, Global, Task};
use merged::{MAC, Merged, or_default};
use own_file::Own;
use rex_client::{BlockAction, Catalog, Error, Server, Update};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// The mode of the keys of copy mode, as `copy/h` in `init.lua`. The terminal is in it, not the
/// window.
pub const COPY_MODE: &str = "copy";

/// The notice about mistakes in the shortcuts.
pub const TOPIC: &str = "shortcuts";

/// Before asking the server again, when it has not answered or cannot be understood.
const PAUSES: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
];

pub struct Shortcuts {
    core: Entity<Core>,
    keymap: Arc<Keymap>,
    /// The defaults and `init.lua`, as they are without the changes of the user.
    unchanged: Keymap,
    server_actions: Vec<ServerAction>,
    /// Where the titles of the actions of blocks are from.
    catalog: Arc<Catalog>,
    diagnostics: Vec<Diagnostic>,
    config: Config,
    /// The file of the app, and what is wrong in it.
    path: Option<PathBuf>,
    own: Own,
    mistake: Option<String>,
    /// The server that knows our actions. Each connection makes a new one.
    server: Option<Arc<Server>>,
    /// What the last notice was about.
    told: Vec<Diagnostic>,
    asking: Option<Task<()>>,
}

/// An action of `init.lua` or of a kind of block.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ServerAction {
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub kind: String,
    /// Empty for the ones that are only for scripts.
    #[serde(default, deserialize_with = "or_default")]
    pub title: String,
    #[serde(default, deserialize_with = "or_default")]
    pub description: String,
    #[serde(default, deserialize_with = "or_default")]
    pub category: String,
    #[serde(default, deserialize_with = "or_default")]
    pub keywords: String,
    /// The JSON Schema of its arguments.
    pub args: Option<Value>,
    #[serde(default, deserialize_with = "or_default")]
    pub repeats: bool,
    /// The keys that its kind of block has for it, with what the user has changed.
    #[serde(default, deserialize_with = "or_default")]
    keys: Vec<BlockKey>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct BlockKey {
    key: String,
    #[serde(default, deserialize_with = "or_default")]
    args: actions::Args,
}

impl ServerAction {
    /// The keys that do it in the block, without arguments. The main one is first.
    pub fn block_keys(&self) -> impl Iterator<Item = Key> {
        let keys = self.keys.iter().filter(|key| key.args.is_empty());
        keys.filter_map(|key| Key::parse(&key.key))
    }

    pub fn needs_arguments(&self) -> bool {
        let required = self
            .args
            .as_ref()
            .and_then(|args| args["required"].as_array());
        required.is_some_and(|names| !names.is_empty())
    }

    /// The kind of block that has this action. `None` for one of `init.lua`.
    pub fn block_type(&self) -> Option<&str> {
        let (block_type, _) = self.name.rsplit_once('.')?;
        (self.kind == "block").then_some(block_type)
    }
}

/// As the server that has the block says it, without the shortcuts. It can be the one of another
/// computer.
impl From<&BlockAction> for ServerAction {
    fn from(action: &BlockAction) -> Self {
        let key = |key: &String| BlockKey {
            key: key.clone(),
            args: actions::Args::default(),
        };
        Self {
            name: action.name.clone(),
            kind: "block".to_owned(),
            title: clean(&action.title, 80),
            description: clean(&action.description, 400),
            category: clean(action.category.as_deref().unwrap_or_default(), 40),
            keywords: clean(&action.keywords, 400),
            args: action.args.clone(),
            repeats: action.repeats,
            keys: action.keys.iter().map(key).collect(),
        }
    }
}

/// Something wrong in the shortcuts.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Diagnostic {
    /// `error`, or `warning` for what may be meant.
    #[serde(default, deserialize_with = "or_default")]
    pub severity: String,
    pub message: String,
    /// `init.lua:12`.
    #[serde(default, deserialize_with = "or_default")]
    pub source: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
struct Config {
    path: Option<PathBuf>,
    hash: Option<String>,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(flatten)]
    merged: Merged,
    #[serde(default, deserialize_with = "or_default")]
    actions: Vec<ServerAction>,
    #[serde(default, deserialize_with = "or_default")]
    diagnostics: Vec<Diagnostic>,
    #[serde(default, deserialize_with = "or_default")]
    config: Config,
}

struct Shared(Entity<Shortcuts>);

impl Global for Shared {}

/// The shortcuts in use. [`start`] must come before.
pub fn get(cx: &App) -> &Shortcuts {
    shared(cx).read(cx)
}

/// To observe them, or to change them.
pub fn shared(cx: &App) -> &Entity<Shortcuts> {
    &cx.global::<Shared>().0
}

/// `path`: the file of the app.
pub fn start(core: &Entity<Core>, path: Option<PathBuf>, cx: &mut App) {
    let core = core.clone();
    let shortcuts = cx.new(|cx| Shortcuts::new(core, path, cx));
    cx.set_global(Shared(shortcuts));
}

impl Shortcuts {
    fn new(core: Entity<Core>, path: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let follow = |this: &mut Self, _, cx: &mut Context<Self>| {
            this.follow_connection(cx);
            this.follow_catalog(cx);
        };
        cx.observe(&core, follow).detach();
        cx.subscribe(&core, |this, _, update: &Update, cx| match update {
            Update::KeymapChanged { hash } if hash.is_none() || *hash != this.config.hash => {
                this.ask(cx)
            }
            _ => {}
        })
        .detach();
        let mut this = Self {
            core,
            keymap: Arc::new(Keymap::defaults()),
            unchanged: Keymap::defaults(),
            server_actions: Vec::new(),
            catalog: Arc::default(),
            diagnostics: Vec::new(),
            config: Config::default(),
            path,
            own: Own::default(),
            mistake: None,
            server: None,
            told: Vec::new(),
            asking: None,
        };
        this.watch(cx);
        this.read_own(cx);
        this
    }

    pub fn keymap(&self) -> &Arc<Keymap> {
        &self.keymap
    }

    /// What `init.lua` and the blocks add to our actions. Those without title are for scripts.
    pub fn server_actions(&self) -> &[ServerAction] {
        &self.server_actions
    }

    pub fn server_action(&self, name: &str) -> Option<&ServerAction> {
        self.server_actions
            .iter()
            .find(|action| action.name == name)
    }

    /// The path of `init.lua`, on the machine of the server.
    pub fn config_path(&self) -> Option<&PathBuf> {
        self.config.path.as_ref()
    }

    /// The same when the server is on this computer: the file can be opened here.
    pub fn config_here(&self, cx: &App) -> Option<PathBuf> {
        let is_here = self.core.read(cx).is_same_computer();
        self.config.path.clone().filter(|_| is_here)
    }

    /// Everything that is wrong, the warnings too.
    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        let mistake = self.mistake.iter().map(|mistake| Diagnostic {
            severity: "error".to_owned(),
            message: mistake.clone(),
            source: "shortcuts.json".to_owned(),
        });
        mistake.chain(self.diagnostics.iter().cloned()).collect()
    }

    pub fn has_errors(&self) -> bool {
        !self.told.is_empty()
    }

    fn errors(&self) -> Vec<Diagnostic> {
        let mut errors = self.diagnostics();
        errors.retain(|diagnostic| diagnostic.severity == "error");
        errors
    }

    fn follow_connection(&mut self, cx: &mut Context<Self>) {
        let state = self.core.read(cx).state();
        let Some(server) = state.server.clone().filter(|_| state.is_connected()) else {
            return;
        };
        let is_known = self
            .server
            .as_ref()
            .is_some_and(|known| Arc::ptr_eq(known, &server));
        if !is_known {
            self.server = Some(server);
            self.ask(cx);
        }
    }

    fn follow_catalog(&mut self, cx: &mut Context<Self>) {
        let catalog = self.core.read(cx).state().catalog.clone();
        if !Arc::ptr_eq(&catalog, &self.catalog) {
            self.catalog = catalog;
            self.name_block_actions();
            cx.notify();
        }
    }

    /// The answer about the shortcuts has no titles for the actions of some blocks. Their types
    /// say them, and come apart.
    fn name_block_actions(&mut self) {
        for action in &mut self.server_actions {
            let mut known = self.catalog.actions.iter();
            if action.title.is_empty()
                && let Some(known) = known.find(|known| known.name == action.name)
            {
                action.title = known.title.clone();
                action.repeats |= known.repeats;
            }
        }
    }

    /// Asks the server for the merged shortcuts. A newer question takes the place of this one.
    /// While there is no good answer, the shortcuts stay as they are.
    fn ask(&mut self, cx: &mut Context<Self>) {
        self.asking = Some(cx.spawn(async move |this, cx| {
            let mut pauses = PAUSES.into_iter();
            // It ends early when the app is closing.
            while let Ok(unchanged) = this.update(cx, |this, cx| {
                let is_changed = !this.own.is_empty();
                is_changed.then(|| this.question(&Own::default(), cx))
            }) {
                let unchanged = match unchanged {
                    Some(answer) => answer.await.ok().map(|answer| answer.merged.into()),
                    None => None,
                };
                // This one comes last: it is the one to keep for the server.
                let Ok(answer) = this.update(cx, |this, cx| this.question(&this.own, cx)) else {
                    return;
                };
                let error = match answer.await {
                    Ok(answer) => {
                        let _ = this.update(cx, |this, cx| {
                            this.take(answer, cx);
                            if this.own.is_empty() {
                                this.unchanged = Keymap::clone(&this.keymap);
                            } else if let Some(unchanged) = unchanged {
                                this.unchanged = unchanged;
                            }
                        });
                        return;
                    }
                    // The next connection asks again.
                    Err(error) if error.is_connection() => return,
                    Err(error) => error,
                };
                eprintln!("dinorex: the server does not merge the shortcuts: {error}");
                if error.is_unsupported() {
                    let _ = this.update(cx, |this, cx| this.do_without_server(cx));
                    return;
                }
                let Some(pause) = pauses.next() else { return };
                cx.background_executor().timer(pause).await;
            }
        }));
    }

    /// With these changes of the user.
    fn question(&self, own: &Own, cx: &App) -> impl Future<Output = Result<Answer, Error>> + use<> {
        const METHOD: &str = "client.keymap";
        let answer = self.core.read(cx).rex().call(METHOD, Self::offer(own));
        async move {
            serde_json::from_value(answer.await?).map_err(|_| Error::BadAnswer {
                method: METHOD.to_owned(),
            })
        }
    }

    fn take(&mut self, answer: Answer, cx: &mut Context<Self>) {
        self.keymap = Arc::new(answer.merged.into());
        self.server_actions = answer.actions;
        self.server_actions.retain(|action| action.kind != "client");
        self.name_block_actions();
        self.diagnostics = answer.diagnostics;
        self.config = answer.config;
        self.changed(cx);
    }

    /// For a server from before `client.keymap`.
    fn do_without_server(&mut self, cx: &mut Context<Self>) {
        self.keymap = Arc::new(Merged::without_server(&self.own).into());
        self.unchanged = Keymap::defaults();
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.tell(cx);
        // The tooltips show shortcuts.
        cx.refresh_windows();
        cx.notify();
    }

    /// Our actions, our default shortcuts and the ones of our file.
    fn offer(own: &Own) -> Value {
        let layer = |name: &str, key: fn(&defaults::Default) -> Option<&str>| {
            let binding = |row: &defaults::Default| {
                let Call { name, args } = &row.call;
                Some(json!({
                    "keys": own_file::spelled(key(row)?), "action": name.as_ref(), "args": args,
                    "mode": row.mode,
                }))
            };
            let bindings: Vec<_> = defaults::DEFAULTS.iter().filter_map(binding).collect();
            json!({"name": name, "bindings": bindings})
        };
        json!({
            "actions": actions::offered(),
            "server_actions": "all",
            "defaults": [layer(MAC, |row| row.mac.as_deref()), layer(DEFAULT, |row| Some(&row.keys))],
            "overrides": [own.layer()],
        })
    }

    /// One notice for all the errors, when they are new.
    fn tell(&mut self, cx: &mut Context<Self>) {
        let errors = self.errors();
        if errors == self.told {
            return;
        }
        if let [first, others @ ..] = &errors[..] {
            let more = match others.len() {
                0 => String::new(),
                count => format!(" And {count} more."),
            };
            let detail = format!("{}: {}{more}", first.source, sentence(&first.message));
            let notice = Notice::new(NoticeKind::Error, "Mistake in Shortcuts")
                .detail(detail)
                .about(TOPIC);
            // Only a mistake in one of these files has a place to go to.
            let file = match first.source.split(':').next() {
                Some("shortcuts.json") => self.path.clone(),
                Some("init.lua") => self.config_here(cx),
                _ => None,
            };
            let notice = match file.filter(|file| file.exists()) {
                Some(file) => notice.button("Open File", move |_, cx| {
                    crate::settings::open_file(&file, cx)
                }),
                None => notice,
            };
            crate::shell::notify(notice, cx);
        }
        self.told = errors;
    }

    fn watch(&self, cx: &mut Context<Self>) {
        let Some(path) = &self.path else { return };
        let mut changes = match own_file::watch(path) {
            Ok(changes) => changes,
            Err(error) => return eprintln!("dinorex: {} is not watched: {error}", path.display()),
        };
        cx.spawn(async move |this, cx| {
            while changes.next().await.is_some() {
                if this.update(cx, |this, cx| this.read_own(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// With a mistake in the file, the shortcuts stay as they were.
    fn read_own(&mut self, cx: &mut Context<Self>) {
        let Some(path) = &self.path else { return };
        let read = Own::read(path);
        self.mistake = read.as_ref().err().cloned();
        match read {
            Ok(own) if own != self.own => {
                self.own = own;
                self.own_changed(cx);
            }
            _ => self.tell(cx),
        }
    }

    fn own_changed(&mut self, cx: &mut Context<Self>) {
        if self.config == Config::default() {
            self.keymap = Arc::new(Merged::without_server(&self.own).into());
            cx.notify();
        }
        self.ask(cx);
    }
}

/// For the recorder of shortcuts. The error is a sentence for the user.
impl Shortcuts {
    /// These keys run this from now on. The other shortcuts of the action stay.
    pub fn set(
        &mut self,
        keys: &[Key],
        call: &Call,
        mode: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.change_own(|own| own.set(keys, call, mode), cx)
    }

    /// Takes a shortcut away, also a default one and one of `init.lua`.
    pub fn remove(&mut self, binding: &Binding, cx: &mut Context<Self>) -> Result<(), String> {
        self.change_own(|own| own.remove(binding), cx)
    }

    /// Forgets what the user has changed for this action.
    pub fn reset(&mut self, action: &str, cx: &mut Context<Self>) -> Result<(), String> {
        self.change_own(|own| own.reset(action), cx)
    }

    /// The shortcuts of the user on keys that a reset would give back to this action. The other
    /// ones share their keys with it from the start.
    pub fn in_the_way(&self, action: &str) -> Vec<Binding> {
        let now = &self.keymap.bindings;
        let others = now.iter().filter(|other| {
            let has_key = |bindings: &[Binding]| {
                let mut own = bindings.iter().filter(|it| it.action == action);
                own.any(|it| it.keys == other.keys && it.mode == other.mode)
            };
            let is_other = other.source == SETTINGS && other.action != action;
            is_other && has_key(&self.unchanged.bindings) && !has_key(now)
        });
        others.cloned().collect()
    }

    /// Resets the action, and removes these others.
    pub fn take_back(
        &mut self,
        action: &str,
        others: &[Binding],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let change = |own: &mut Own| {
            others.iter().for_each(|other| own.remove(other));
            own.reset(action);
        };
        self.change_own(change, cx)
    }

    /// Forgets everything that the user has changed.
    pub fn reset_all(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        self.change_own(Own::reset_all, cx)
    }

    /// Whether the user has changed anything.
    pub fn has_changes(&self) -> bool {
        !self.own.is_empty()
    }

    /// The changes of the user, as lines for `init.lua`.
    pub fn as_lua(&self) -> String {
        lua::written(&self.own)
    }

    /// Whether there is something to reset.
    pub fn is_changed(&self, action: &str) -> bool {
        self.own.changes(action)
    }

    fn change_own(
        &mut self,
        change: impl FnOnce(&mut Own),
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let path = self
            .path
            .as_ref()
            .ok_or("There is no file for shortcuts.")?;
        // It can have changed a moment ago.
        let own = Own::read(path);
        let mut own = own.map_err(|error| format!("shortcuts.json has a mistake. {error}"))?;
        change(&mut own);
        own.check()?;
        own.write(path)
            .map_err(|error| format!("shortcuts.json is not saved: {error}."))?;
        self.own = own;
        self.mistake = None;
        self.own_changed(cx);
        Ok(())
    }
}

fn sentence(message: &str) -> String {
    crate::failure::sentence(message)
}
