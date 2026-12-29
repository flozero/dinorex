//! Everything the app can do, in one list. Menus, tooltips, shortcuts, `rex do` and later the
//! palette read it.
//!
//! # To add an action
//!
//! 1. Add a line to `list.rs`. The name is the one Rex for Mac uses, with the same arguments.
//!    What only this app has starts with `dinorex.`. Leave out what does not work yet.
//! 2. Say when it can act, with [`Action::needs`] and [`Action::only_if`]. An action that cannot
//!    act is grey in menus, its shortcut does nothing, and `rex do` hears why.
//! 3. If it has a default shortcut, add a line to `keymap/defaults.rs`.
//!
//! The settings need nothing: `settings.rs` makes an action for each one.
//!
//! A held key runs it once, unless it has `.repeats()`.
//!
//! # To use one
//!
//! ```ignore
//! let call = Call::from("pane.split").with("direction", "right");
//! actions::dispatch(call.clone(), window, cx);        // from a button, on the focused pane
//! actions::perform(workspace, &call, window, cx)?;    // in the workspace: says why it does not run
//! actions::why_not(&call, workspace, cx);             // `None`: it can act now
//! actions::shortcut("client.tab.new", cx);            // for a tooltip: `Alt+T`
//! for action in actions::for_palette() { … }          // for a list of what can be run
//! ```
//!
//! The actions of `init.lua` and of blocks go through the same functions, by their name. The
//! ones to show are in [`crate::keymap::Shortcuts::server_actions`].

pub mod args;
pub mod copy_mode;
mod do_it;
mod list;
mod needs;
mod settings;

pub use args::Args;

use crate::keymap;
use crate::remote;
use crate::workspace::Workspace;
use args::Param;
use dinorex_ui::settings::list::Setting;
use gpui::{App, Context, SharedString, Window};
use list::ACTIONS;
use needs::Need;
use serde_json::{Value, json};
use std::sync::LazyLock;

/// What `rex actions` and the palette group by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Window,
    App,
    Session,
    Tab,
    Pane,
    Keys,
    View,
    Settings,
}

type Run = fn(&mut Workspace, &Args, &mut Window, &mut Context<Workspace>);
/// Says why the action cannot act with these arguments.
type Refuse = fn(&Args, &Workspace, &App) -> Option<&'static str>;

#[derive(Clone)]
pub struct Action {
    pub name: &'static str,
    pub title: &'static str,
    pub category: Category,
    /// Other words to find it.
    pub keywords: &'static str,
    params: &'static [Param],
    /// It runs again and again while its key is held.
    pub repeats: bool,
    /// It can ask before it closes something. Run again, it answers. The others cancel the
    /// question.
    asks: bool,
    /// It only makes sense in a menu.
    menu_only: bool,
    /// It only makes sense as a shortcut: the palette does not list it.
    keys_only: bool,
    /// It opens a page of the palette.
    pub opens_page: bool,
    needs: &'static [Need],
    refuse: Option<Refuse>,
    run: Run,
    /// The setting that it changes, instead of `run`.
    pub setting: Option<&'static Setting>,
}

/// An action with its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub name: SharedString,
    pub args: Args,
}

impl From<&'static str> for Call {
    fn from(name: &'static str) -> Self {
        Self {
            name: name.into(),
            args: Args::default(),
        }
    }
}

impl Call {
    pub fn with(mut self, name: &str, value: impl Into<Value>) -> Self {
        self.args.0.insert(name.to_owned(), value.into());
        self
    }
}

/// Why an action did not run. Both are sentences for the user.
#[derive(Clone, Debug, PartialEq)]
pub enum NotDone {
    /// It cannot act now.
    Unavailable(&'static str),
    /// There is no such action, or its arguments are wrong.
    Wrong(String),
}

/// The ones of `list.rs`, then one for each setting.
fn all() -> &'static [Action] {
    static ALL: LazyLock<Vec<Action>> =
        LazyLock::new(|| ACTIONS.iter().cloned().chain(settings::actions()).collect());
    &ALL
}

impl Action {
    /// The JSON Schema of its arguments, if it takes any.
    pub fn schema(&self) -> Option<Value> {
        (!self.params.is_empty()).then(|| args::schema(self.params))
    }

    /// Whether it needs an argument: the palette cannot run it alone.
    pub fn needs_arguments(&self) -> bool {
        self.params.iter().any(|param| param.required)
    }

    pub fn check(&self, args: &Args) -> Result<(), String> {
        args::check(self.params, args)
    }

    /// Whether it is about the app alone: any window will do, whatever computer it shows.
    pub fn is_about_the_app(&self) -> bool {
        let is_about = matches!(
            self.category,
            Category::App | Category::Settings | Category::View
        );
        is_about && self.needs.is_empty()
    }

    fn why_not(&self, args: &Args, workspace: &Workspace, cx: &App) -> Option<&'static str> {
        let missing = self.missing(workspace, cx);
        missing.or_else(|| self.refuse?(args, workspace, cx))
    }

    /// Why it cannot run now, whatever its arguments.
    fn missing(&self, workspace: &Workspace, cx: &App) -> Option<&'static str> {
        let mut needs = self.needs.iter();
        needs.find_map(|need| need.missing(workspace, cx))
    }
}

/// An action of this app. `None` for one of the server, or for a wrong name.
pub fn find(name: &str) -> Option<&'static Action> {
    all().iter().find(|action| action.name == name)
}

/// The actions that can be found and bound to keys.
pub fn for_people() -> impl Iterator<Item = &'static Action> {
    all().iter().filter(|action| !action.menu_only)
}

/// The ones to run from a list. One for each side takes the place of the one that asks which side.
pub fn for_palette() -> impl Iterator<Item = &'static Action> {
    let has_sides = |action: &Action| {
        let is_side = |other: &Action| {
            let end = other.name.strip_prefix(action.name);
            end.is_some_and(|end| end.starts_with('.'))
        };
        action.needs_arguments() && all().iter().any(is_side)
    };
    for_people().filter(move |action| !action.keys_only && !has_sides(action))
}

/// Why this cannot run now, before its arguments are known.
pub fn missing(name: &str, workspace: &Workspace, cx: &App) -> Option<&'static str> {
    match find(name) {
        Some(action) if action.needs_arguments() => action.missing(workspace, cx),
        Some(action) => action.why_not(&Args::default(), workspace, cx),
        None => remote::why_not(name, workspace, cx),
    }
}

pub fn opens_page(name: &str) -> bool {
    find(name).is_some_and(|action| action.opens_page)
}

/// Whether it acts on the current pane, tab or session. A script can always want to.
pub fn needs_place(name: &str) -> bool {
    find(name).is_none_or(|action| action.needs.iter().any(|need| need.is_place()))
}

/// Whether it can hide the open pages, or put others in their place.
pub fn takes_over(name: &str) -> bool {
    let takes_over =
        |action: &Action| action.opens_page || action.asks || name == "client.palette.toggle";
    find(name).is_some_and(takes_over)
}

/// What people read for an action with its arguments: `Split Pane · Right`.
pub fn title(call: &Call, cx: &App) -> SharedString {
    let title: SharedString = match find(&call.name) {
        Some(action) => action.title.into(),
        None => {
            let action = keymap::get(cx).server_action(&call.name);
            let title = action.map(|action| &action.title);
            let title = title.filter(|title| !title.is_empty());
            title.map_or(call.name.clone(), |title| title.clone().into())
        }
    };
    let values = call.args.0.values().filter_map(|value| match value {
        Value::String(text) => Some(args::readable(text)),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    });
    let values: Vec<_> = values.collect();
    match values.is_empty() {
        true => title,
        false => format!("{title} · {}", values.join(", ")).into(),
    }
}

/// Says why this cannot run now. `None`: it can.
pub fn why_not(call: &Call, workspace: &Workspace, cx: &App) -> Option<&'static str> {
    match find(&call.name) {
        Some(action) if action.check(&call.args).is_err() => Some("Its arguments are wrong."),
        Some(action) => action.why_not(&call.args, workspace, cx),
        None => remote::why_not(&call.name, workspace, cx),
    }
}

/// Whether a held key runs this again and again.
pub fn repeats(name: &str, cx: &App) -> bool {
    match find(name) {
        Some(action) => action.repeats,
        None => {
            let action = keymap::get(cx).server_action(name);
            action.is_some_and(|action| action.repeats)
        }
    }
}

/// Runs an action, about the pane, tab or session of the open menu if there is one.
pub fn perform(
    workspace: &mut Workspace,
    call: &Call,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Result<(), NotDone> {
    perform_from(rex_client::Origin::Palette, workspace, call, window, cx)
}

/// The same, for an action of the server that wants to know what ran it.
pub fn perform_from(
    origin: rex_client::Origin,
    workspace: &mut Workspace,
    call: &Call,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Result<(), NotDone> {
    let action = find(&call.name);
    if let Some(action) = action {
        action.check(&call.args).map_err(NotDone::Wrong)?;
    }
    if let Some(reason) = why_not(call, workspace, cx) {
        return Err(NotDone::Unavailable(reason));
    }
    if !action.is_some_and(|action| action.asks) {
        workspace.cancel_question(window, cx);
    }
    match action {
        Some(Action {
            setting: Some(setting),
            ..
        }) => settings::perform(setting, &call.args, cx).map_err(NotDone::Wrong)?,
        Some(action) if origin == rex_client::Origin::Api && action.name == "pane.paste" => {
            do_it::paste_for_script(workspace, window, cx)
        }
        Some(action) => (action.run)(workspace, &call.args, window, cx),
        None => remote::run(workspace, call, origin, window, cx),
    }
    Ok(())
}

/// Sends an action to the workspace of the window, from a button. An open popup can keep it.
pub fn dispatch(call: impl Into<Call>, window: &mut Window, cx: &mut App) {
    window.dispatch_action(Box::new(RunCall(call.into())), cx);
}

/// What [`dispatch`] and the shortcuts send through the window.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = dinorex, no_json)]
pub struct RunCall(pub Call);

/// The main shortcut of an action, as people read it.
pub fn shortcut(call: impl Into<Call>, cx: &App) -> Option<SharedString> {
    let (call, shortcuts) = (call.into(), keymap::get(cx));
    if let Some(keys) = shortcuts.keymap().shortcut(&call) {
        return Some(keys.into());
    }
    let action = shortcuts.server_action(&call.name)?;
    let key = action.block_keys().next()?;
    let is_plain = call.args.is_empty();
    is_plain.then(|| keymap::readable_keys(&[key]).into())
}

/// What the server knows of our actions.
pub fn offered() -> Vec<Value> {
    let offer = |action: &Action| {
        let mut offer = json!({
            "name": action.name,
            "kind": "client",
            "title": action.title,
            "category": format!("{:?}", action.category),
            "keywords": action.keywords,
            "repeats": action.repeats,
        });
        if let Some(schema) = action.schema() {
            offer["args"] = schema;
        }
        offer
    };
    for_people().map(offer).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_are_unique() {
        let names: HashSet<_> = all().iter().map(|action| action.name).collect();
        assert_eq!(names.len(), all().len());
        assert!(all().iter().all(|action| action.name.contains('.')));
    }

    #[test]
    fn the_server_hears_of_what_people_can_run() {
        let offered = offered();
        let find = |name| offered.iter().find(|offer| offer["name"] == name);
        let split = find("pane.split").unwrap();
        assert_eq!(split["args"]["required"], json!(["direction"]));
        assert_eq!(split["category"], "Pane");
        assert!(find("pane.zoom").unwrap().get("args").is_none());
        assert!(find("dinorex.link.open").is_none());
    }
}
