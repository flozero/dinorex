//! The types of blocks that the server can make, and what a person can do in them.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::calls::parse;
use crate::shared::{Link, Shared};
use crate::view::{Availability, Block, or_default};

/// Every type of block, of Rex and of its plugins. The server tells when the list changes, for
/// example after the user saved a plugin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Catalog {
    pub types: Vec<BlockType>,
    pub actions: Vec<BlockAction>,
    /// Goes up with each change, until the server starts again.
    generation: u64,
}

/// A type of block. Make one with [`crate::BlockSpec`].
#[derive(Clone, Debug, PartialEq)]
pub struct BlockType {
    /// Such as `com.superlogical.terminal.shell`.
    pub flavor: String,
    /// The one who makes it: the first part of the flavor, and of the names of its actions.
    pub creator: String,
    pub title: String,
    pub description: String,
    /// The plugin of the user that it comes from.
    pub plugin: Option<String>,
    pub needs: Needs,
    /// Things can be dragged out of it, with [`crate::Rex::drag`].
    pub gives: bool,
    /// What can be dropped on it, with [`crate::Rex::drop_on`]: `file`, `directory`, or a type
    /// such as `text/plain`.
    pub accepts: Vec<String>,
    /// The types of files that it shows, such as `image/*`.
    pub opens: Vec<String>,
    /// The JSON Schema of its options.
    pub options: Value,
    /// Why the server cannot make one now.
    pub unavailable: Option<Availability>,
}

/// What this client has to do for a type of block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    /// Draw it as a terminal: [`crate::Rex::open_terminal`]. The block does the rest.
    Terminal,
    /// The welcome screen of Rex. The app draws it itself.
    Welcome,
    /// No window: [`crate::Rex::upload`] and [`crate::Rex::download`] make it when they need it.
    Files,
    /// No window: [`crate::Rex::open_tunnel`] makes it.
    Tunnel,
    /// No window: [`crate::Rex::microphone`] makes it.
    Microphone,
    /// No window: [`crate::Rex::speaker`] makes it.
    Speaker,
    /// A type from after this client. It can only say so.
    Unknown,
}

/// Something that a person can do in a block. Run it with [`crate::Rex::run_action`].
#[derive(Clone, Debug, PartialEq)]
pub struct BlockAction {
    /// The full name, as in the configuration file.
    pub name: String,
    /// It works in the blocks of this creator only.
    pub creator: String,
    pub title: String,
    pub description: String,
    pub category: Option<String>,
    /// More words to find it.
    pub keywords: String,
    /// The JSON Schema of its arguments. An action with fixed ones takes none.
    pub args: Option<Value>,
    /// Holding the key does it again.
    pub repeats: bool,
    /// The keys that the block has for it by itself, such as `ctrl+d`. The user may have others
    /// in the configuration file.
    pub keys: Vec<String>,
}

impl Catalog {
    pub fn block_type(&self, flavor: &str) -> Option<&BlockType> {
        self.types.iter().find(|one| one.flavor == flavor)
    }

    /// Finds an action by its full name.
    pub fn action(&self, name: &str) -> Option<&BlockAction> {
        self.actions.iter().find(|action| action.name == name)
    }

    /// The actions for a block of this type.
    pub fn actions_of(&self, flavor: &str) -> impl Iterator<Item = &BlockAction> {
        let creator = self.block_type(flavor).map(|one| one.creator.as_str());
        let actions = self.actions.iter();
        actions.filter(move |action| Some(action.creator.as_str()) == creator)
    }
}

impl Needs {
    /// What a block shows decides. The names are for the ones that show nothing.
    fn of(flavor: &str, ui: &[String]) -> Self {
        if ui.iter().any(|kind| kind == "terminal") {
            return Needs::Terminal;
        }
        match flavor {
            "com.superlogical.onboarding.onboarding" => Needs::Welcome,
            "com.superlogical.fs.fs" => Needs::Files,
            "com.superlogical.tunnel.dial" | "com.superlogical.tunnel.listen" => Needs::Tunnel,
            "com.superlogical.audio.microphone" => Needs::Microphone,
            "com.superlogical.audio.speaker" => Needs::Speaker,
            _ => Needs::Unknown,
        }
    }
}

impl Block {
    /// What this client has to do for the block.
    pub fn needs(&self) -> Needs {
        Needs::of(&self.flavor, self.ui.as_deref().unwrap_or_default())
    }
}

/// Reads the list. The app sees it once it is there.
pub(crate) fn refresh(shared: &Arc<Shared>, link: Link) {
    let shared = shared.clone();
    shared.runtime.clone().spawn(async move {
        const METHOD: &str = "block_creator.list";
        let answer = link.control.call(METHOD, &json!({})).await;
        match answer.and_then(|answer| parse::<List>(METHOD, answer.payload)) {
            Ok(list) => {
                let is_new = shared
                    .model()
                    .set_catalog(&link.instance_id, list.into_catalog());
                if is_new {
                    shared.changed();
                }
            }
            Err(error) if error.is_connection() => {}
            Err(error) => log::warn!("could not read the types of blocks: {error}"),
        }
    });
}

impl Catalog {
    /// Whether it replaces the other list of the same server. Answers can cross.
    pub(crate) fn is_after(&self, other: &Catalog) -> bool {
        self.generation > other.generation
    }
}

// As the server writes it.

#[derive(Deserialize)]
struct List {
    #[serde(default, deserialize_with = "or_default")]
    creators: Vec<Value>,
    #[serde(default)]
    generation: u64,
}

#[derive(Deserialize)]
struct Creator {
    name: String,
    plugin: Option<String>,
    availability: Option<Availability>,
    #[serde(default, deserialize_with = "or_default")]
    flavors: Vec<Flavor>,
    #[serde(default, deserialize_with = "or_default")]
    api: Api,
}

#[derive(Deserialize)]
struct Flavor {
    flavor: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    options_schema: Value,
    #[serde(default, deserialize_with = "or_default")]
    ui: Vec<String>,
    #[serde(default)]
    drag: bool,
    #[serde(default, deserialize_with = "or_default")]
    drop: Vec<String>,
    #[serde(default, deserialize_with = "or_default")]
    open: Vec<Opens>,
}

#[derive(Deserialize)]
struct Opens {
    #[serde(default, deserialize_with = "or_default")]
    types: Vec<String>,
}

#[derive(Default, Deserialize)]
struct Api {
    #[serde(default, deserialize_with = "or_default")]
    methods: BTreeMap<String, Method>,
    #[serde(default, deserialize_with = "or_default")]
    keys: Vec<Key>,
}

/// A method can be an action itself, and can have more of them with fixed arguments.
#[derive(Deserialize)]
struct Method {
    #[serde(default)]
    input_schema: Value,
    action: Option<Action>,
    #[serde(default, deserialize_with = "or_default")]
    actions: Vec<Action>,
}

#[derive(Deserialize)]
struct Action {
    /// Left out when it is the one of the method.
    name: Option<String>,
    title: String,
    #[serde(default)]
    description: String,
    category: Option<String>,
    #[serde(default)]
    keywords: String,
    #[serde(default)]
    repeats: bool,
    #[serde(default, deserialize_with = "or_default")]
    args: Map<String, Value>,
}

#[derive(Deserialize)]
struct Key {
    key: String,
    /// The name of a method.
    action: String,
    #[serde(default, deserialize_with = "or_default")]
    args: Map<String, Value>,
}

impl List {
    fn into_catalog(self) -> Catalog {
        let mut catalog = Catalog {
            generation: self.generation,
            ..Catalog::default()
        };
        for creator in self.creators {
            match Creator::deserialize(creator) {
                Ok(creator) => creator.add_to(&mut catalog),
                // The others still work.
                Err(error) => log::warn!("a type of block has an unknown form: {error}"),
            }
        }
        catalog
    }
}

impl Creator {
    fn add_to(self, catalog: &mut Catalog) {
        for flavor in self.flavors {
            catalog.types.push(BlockType {
                needs: Needs::of(&flavor.flavor, &flavor.ui),
                flavor: flavor.flavor,
                creator: self.name.clone(),
                title: flavor.title,
                description: flavor.description,
                plugin: self.plugin.clone(),
                gives: flavor.drag,
                accepts: flavor.drop,
                opens: flavor.open.into_iter().flat_map(|one| one.types).collect(),
                options: flavor.options_schema,
                unavailable: self.availability.clone(),
            });
        }
        for (method, api) in self.api.methods {
            for action in api.action.into_iter().chain(api.actions) {
                let keys = self.api.keys.iter();
                let keys = keys.filter(|key| key.action == method && key.args == action.args);
                let name = action.name.as_ref().unwrap_or(&method);
                let is_method = *name == method && action.args.is_empty();
                let name = format!("{}.{name}", self.name);
                // The server can write the one of the method in both places.
                if catalog.actions.iter().any(|other| other.name == name) {
                    continue;
                }
                catalog.actions.push(BlockAction {
                    name,
                    creator: self.name.clone(),
                    keys: keys.map(|key| key.key.clone()).collect(),
                    title: action.title,
                    description: action.description,
                    category: action.category,
                    keywords: action.keywords,
                    args: is_method.then(|| api.input_schema.clone()),
                    repeats: action.repeats,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(list: Value) -> Catalog {
        serde_json::from_value::<List>(list).unwrap().into_catalog()
    }

    #[test]
    fn reads_types_and_actions() {
        let catalog = read(json!({"generation": 3, "creators": [
            {"name": "com.example.notes", "plugin": "notes", "api": {},
             "availability": {"state": "unavailable", "reason": "plugin_crashed"},
             "flavors": [{"flavor": "com.example.notes.list", "title": "Notes",
                          "ui": ["new", "terminal"], "options_schema": true}]},
            {"name": "com.example.old", "flavors": null, "api": {"methods": null}},
            {"name": 7},
            {"name": "com.superlogical.fs", "flavors": [
                {"flavor": "com.superlogical.fs.fs"},
                {"flavor": "com.superlogical.fs.later"}],
             "api": {
                "methods": {
                    "read": {"description": "For programs"},
                    "down": {"action": {"title": "Down", "repeats": true},
                             "actions": [{"name": "down", "title": "Down"}, {"name": "far", "title": "Far", "args": {"by": 9}}]}},
                "keys": [{"key": "j", "action": "down", "title": ""},
                         {"key": "J", "action": "down", "args": {"by": 9}, "title": ""}]}}]}));
        let notes = catalog.block_type("com.example.notes.list").unwrap();
        assert_eq!(notes.needs, Needs::Terminal);
        assert_eq!(notes.plugin.as_deref(), Some("notes"));
        assert!(notes.unavailable.is_some());
        let needs = |flavor| catalog.block_type(flavor).unwrap().needs;
        assert_eq!(needs("com.superlogical.fs.fs"), Needs::Files);
        assert_eq!(needs("com.superlogical.fs.later"), Needs::Unknown);

        let actions: Vec<_> = catalog
            .actions_of("com.superlogical.fs.fs")
            .map(|action| (action.name.as_str(), action.keys.join(" "), action.repeats))
            .collect();
        let (down, far) = ("com.superlogical.fs.down", "com.superlogical.fs.far");
        assert_eq!(
            actions,
            [(down, "j".into(), true), (far, "J".into(), false)]
        );
        assert_eq!(catalog.actions_of("com.example.notes.list").count(), 0);
        assert_eq!(catalog.actions_of("nothing").count(), 0);
    }

    #[test]
    fn an_older_answer_does_not_replace_a_newer_one() {
        let list = |generation| read(json!({"generation": generation}));
        assert!(list(2).is_after(&list(1)));
        assert!(!list(1).is_after(&list(2)));
    }
}
