//! Change Shortcut: the list of actions, then the shortcuts of one of them.

use super::{Choice, Content, Recorder, Then};
use crate::actions::{self, Call};
use crate::keymap::{self, Binding, readable_keys};
use crate::workspace::Workspace;
use dinorex_ui::Icon;
use dinorex_ui::picker::{Item, Page, Section};
use gpui::{App, Context, SharedString};

const ADD: &str = "add";
const RESET: &str = "reset";

/// Every action that can have a shortcut.
pub struct ActionList;

impl Content for ActionList {
    fn page(&self, _: &Workspace, cx: &App) -> Page {
        let item = |name: SharedString, title: SharedString, keywords: &str| {
            let call = Call {
                name: name.clone(),
                args: Default::default(),
            };
            let item = Item::new(name.clone(), title)
                .keywords(format!("{keywords} {name}"))
                .opens_page();
            match actions::shortcut(call, cx) {
                Some(keys) => item.shortcut(keys),
                None => item,
            }
        };
        let ours = actions::for_people();
        let ours =
            ours.map(|action| item(action.name.into(), action.title.into(), action.keywords));
        let theirs = keymap::get(cx).server_actions().iter();
        let theirs = theirs.filter(|action| !action.title.is_empty());
        let theirs = theirs.map(|action| {
            let (name, title) = (action.name.clone(), action.title.clone());
            item(name.into(), title.into(), &action.keywords)
        });
        let sections = vec![Section::new(ours.chain(theirs).collect())];
        Page::new("shortcuts", "Search actions…", sections).titled("Change Shortcut")
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, _: &mut Context<Workspace>) -> Then {
        match choice {
            Choice::Item(name) => Then::Open(Box::new(ActionKeys::new(Call {
                name,
                args: Default::default(),
            }))),
            _ => Then::Stay,
        }
    }
}

/// The shortcuts of an action.
pub struct ActionKeys {
    call: Call,
}

impl ActionKeys {
    pub fn new(call: Call) -> Self {
        Self { call }
    }

    fn bindings(&self, cx: &App) -> Vec<Binding> {
        bindings_of(&self.call.name, cx)
    }

    fn needs_arguments(&self) -> bool {
        actions::find(&self.call.name).is_some_and(|action| action.needs_arguments())
    }
}

/// The shortcuts of an action, in every mode.
pub fn bindings_of(action: &str, cx: &App) -> Vec<Binding> {
    let keymap = keymap::get(cx).keymap().clone();
    let bindings = keymap.bindings.iter();
    let own = bindings.filter(|binding| binding.action == action);
    own.cloned().collect()
}

/// What a row is about. Its place in the list would be the one of another shortcut once this one is
/// removed.
fn id(binding: &Binding) -> String {
    let Binding {
        source, mode, args, ..
    } = binding;
    let keys = readable_keys(&binding.keys);
    format!("{source} {mode:?} {keys} {args:?}")
}

/// Who gave this shortcut.
pub fn origin(binding: &Binding) -> String {
    match binding.source.as_str() {
        keymap::DEFAULT => "Default".to_owned(),
        keymap::SETTINGS => "Yours".to_owned(),
        source => source.to_owned(),
    }
}

impl Content for ActionKeys {
    fn page(&self, _: &Workspace, cx: &App) -> Page {
        let bindings = self.bindings(cx);
        let item = |binding: &Binding| {
            let item = Item::new(id(binding), readable_keys(&binding.keys)).detail(origin(binding));
            let about = match (&binding.mode, binding.args.is_empty()) {
                (Some(mode), _) => Some(format!("In the mode {mode}")),
                (None, false) => Some(actions::title(&binding.call(), cx).to_string()),
                (None, true) => None,
            };
            match about {
                Some(about) => item.subtitle(about),
                None => item,
            }
        };
        let shortcuts = bindings.iter().map(item).collect();
        let add = Item::new(ADD, "Add Shortcut…").icon(Icon::Plus);
        let add = match self.needs_arguments() {
            true => add.disabled("It needs a value: write its shortcut in init.lua."),
            false => add,
        };
        let reset = Item::new(RESET, "Reset to Default").icon(Icon::Retry);
        let reset = match keymap::get(cx).is_changed(&self.call.name) {
            true => {
                let others = keymap::get(cx).in_the_way(&self.call.name);
                let taken = others.iter().map(|other| {
                    let title = actions::title(&other.call(), cx);
                    format!("{} from {title}", readable_keys(&other.keys))
                });
                match others.is_empty() {
                    true => reset,
                    false => {
                        let taken: Vec<_> = taken.collect();
                        reset.subtitle(format!("Takes back {}", taken.join(", ")))
                    }
                }
            }
            false => reset.disabled("Nothing was changed."),
        };
        let sections = vec![
            Section::new(shortcuts),
            Section::after_line(vec![add, reset]),
        ];
        Page::new("shortcut", "Shortcuts", sections)
            .titled(actions::title(&self.call, cx))
            .action("remove", "Remove", "backspace")
            .enter("Change")
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        let binding = |item: &str, cx: &App| {
            let mut bindings = self.bindings(cx).into_iter();
            bindings.find(|binding| id(binding) == item)
        };
        let shortcuts = keymap::shared(cx).clone();
        let done = match choice {
            Choice::Item(item) if item == ADD => {
                return Then::Record(Box::new(Recorder::new(self.call.clone(), None, cx)));
            }
            Choice::Item(item) if item == RESET => shortcuts.update(cx, |shortcuts, cx| {
                let others = shortcuts.in_the_way(&self.call.name);
                shortcuts.take_back(&self.call.name, &others, cx)
            }),
            Choice::Item(item) => {
                return match binding(&item, cx) {
                    Some(old) => Then::Record(Box::new(Recorder::new(old.call(), Some(old), cx))),
                    None => Then::Stay,
                };
            }
            Choice::Action { item, .. } => match binding(&item, cx) {
                Some(old) => shortcuts.update(cx, |shortcuts, cx| shortcuts.remove(&old, cx)),
                // On another row the key goes back, as everywhere.
                None => return Then::Back,
            },
            Choice::Items(_) | Choice::Text(_) => return Then::Stay,
        };
        match done {
            Ok(()) => Then::Stay,
            Err(why) => Then::Refuse(why.into()),
        }
    }
}
