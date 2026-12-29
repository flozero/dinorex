//! The first page of the palette: every action, then the sessions and the tabs.

use super::{ActionKeys, Choice, Content, SettingPage, Then, arguments, go_to, host_list};
use crate::actions::{self, Action, Call};
use crate::core::kinds;
use crate::hosts;
use crate::keymap::{self, ServerAction};
use crate::remote;
use crate::workspace::Workspace;
use dinorex_ui::picker::{Heading, Item, Page, Section};
use dinorex_ui::settings::list::{Control, Setting, section_of};
use dinorex_ui::{Icon, Settings};
use gpui::{App, Context, SharedString};
use rex_client::Address;

pub const ID: &str = "commands";

/// What people look for most, in the order of the Mac app. The others follow in the order of the
/// list of actions.
const FIRST: [&str; 13] = [
    "session.switch",
    "session.rename",
    "client.tab.rename",
    "session.new",
    "client.tab.new",
    "pane.go_to_directory",
    "client.window.new",
    "client.tab.previous",
    "client.tab.next",
    "client.tab.move.backward",
    "client.tab.move.forward",
    "client.tab.move_to_new_window",
    "pane.go_to",
];

const ACTION: &str = "action:";
const HOST: &str = "host:";

#[derive(Default)]
pub struct Commands {
    typed: String,
}

impl Content for Commands {
    fn page(&self, workspace: &Workspace, cx: &App) -> Page {
        let first = FIRST.iter().filter_map(|name| actions::find(name));
        let others = actions::for_palette().filter(|action| !FIRST.contains(&action.name));
        let ours = first.chain(others);
        let mut commands: Vec<_> = ours
            .map(|action| ours_item(action, workspace, cx))
            .collect();
        let theirs = keymap::get(cx).server_actions().iter();
        // Those without title are for scripts. The ones of blocks are apart, for this pane only.
        let is_lua =
            |action: &&ServerAction| !action.title.is_empty() && action.block_type().is_none();
        let theirs = theirs.filter(is_lua);
        commands.extend(theirs.map(|action| server_item(action, workspace, cx)));

        let sections = vec![
            Section::new(self.new_host().into_iter().collect()),
            Section::after_line(commands),
            block_section(workspace, cx),
            Section::titled("Sessions", sessions(workspace, cx)),
            Section::titled("Tabs", go_to::tabs(workspace, cx)),
        ];
        Page::new(ID, "Search commands, sessions, and tabs…", sections)
            .action("keys", "Change Shortcut", "ctrl-enter")
            .enter("Run")
    }

    fn typed(&mut self, text: &str, _: &mut Workspace, _: &mut Context<Workspace>) {
        self.typed = text.trim().to_owned();
    }

    fn choose(&mut self, choice: Choice, _: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        match choice {
            Choice::Item(item) => match item.strip_prefix(ACTION) {
                Some(name) => {
                    let call = call(name);
                    let setting = actions::find(name).and_then(|action| action.setting);
                    if let Some(page) = setting.and_then(|it| SettingPage::of(it, cx)) {
                        return Then::Open(Box::new(page));
                    }
                    match arguments::Arguments::of(&call, cx) {
                        Some(page) => Then::Open(Box::new(page)),
                        None => Then::Run(call),
                    }
                }
                None => match item.strip_prefix(HOST) {
                    Some(address) => host_list::add("", address, cx),
                    None => go_to::go(&item, cx),
                },
            },
            Choice::Action { item, .. } => match item.strip_prefix(ACTION) {
                Some(name) => Then::Open(Box::new(ActionKeys::new(call(name)))),
                None => Then::Stay,
            },
            Choice::Items(_) | Choice::Text(_) => Then::Stay,
        }
    }
}

impl Commands {
    /// Someone who types the address of a host wants to go there.
    fn new_host(&self) -> Option<Item> {
        let typed = &self.typed;
        let is_address = typed.contains("://") && Address::read(typed).is_ok();
        is_address.then(|| {
            Item::new(format!("{HOST}{typed}"), format!("Add Host {typed}"))
                .icon(Icon::HostPlus)
                .keywords(typed.clone())
        })
    }
}

/// What the block of the pane can do.
fn block_section(workspace: &Workspace, cx: &App) -> Section {
    let catalog = &workspace.core().read(cx).state().catalog;
    let title = match workspace.current_block(cx) {
        Some(block) => kinds::title(&block, catalog),
        None => SharedString::default(),
    };
    let actions = remote::block_actions(workspace, cx);
    let items = actions
        .into_iter()
        .map(|action| server_item(action, workspace, cx));
    Section::titled(title, items.collect())
}

/// The actions of the block alone, for its menu.
pub struct BlockActions;

impl Content for BlockActions {
    fn page(&self, workspace: &Workspace, cx: &App) -> Page {
        let section = block_section(workspace, cx);
        let title = match &section.heading {
            Heading::Text(title) => title.clone(),
            _ => SharedString::default(),
        };
        Page::new(
            "block-actions",
            "Search actions…",
            vec![Section::new(section.items)],
        )
        .titled(title)
        .action("keys", "Change Shortcut", "ctrl-enter")
        .enter("Run")
    }

    fn choose(&mut self, choice: Choice, w: &mut Workspace, cx: &mut Context<Workspace>) -> Then {
        Commands::default().choose(choice, w, cx)
    }
}

fn call(name: &str) -> Call {
    Call {
        name: name.to_owned().into(),
        args: Default::default(),
    }
}

fn ours_item(action: &'static Action, workspace: &Workspace, cx: &App) -> Item {
    let call = Call::from(action.name);
    let item = Item::new(format!("{ACTION}{}", action.name), action.title)
        .keywords(format!("{} {}", action.keywords, action.name));
    let item = match actions::shortcut(call, cx) {
        Some(keys) => item.shortcut(keys),
        None => item,
    };
    let item = match &action.setting {
        Some(setting) => item.subtitle(place(setting)).detail(shown(setting, cx)),
        None => item,
    };
    let has_choices = action
        .setting
        .is_some_and(|setting| setting.control != Control::Switch);
    let item = match action.opens_page || action.needs_arguments() || has_choices {
        true => item.opens_page(),
        false => item,
    };
    match actions::missing(action.name, workspace, cx) {
        Some(why) => item.disabled(why),
        None => item,
    }
}

/// Where a setting is.
fn place(setting: &Setting) -> String {
    let page = section_of(setting).map_or("", |section| section.page.title());
    format!("Settings › {page}")
}

/// Its value, for what fits in a word.
fn shown(setting: &Setting, cx: &App) -> SharedString {
    let value = setting.value(Settings::get(cx)).unwrap_or_default();
    match setting.control {
        Control::Switch => if value == true { "On" } else { "Off" }.into(),
        Control::Choices(choices) | Control::Colors(choices) => {
            let mut choices = choices.iter();
            let choice = choices.find(|choice| value == choice.name);
            choice.map_or("", |choice| choice.label).into()
        }
        Control::Font | Control::FontStyle | Control::Theme { .. } => {
            value.as_str().unwrap_or_default().to_owned().into()
        }
        _ => SharedString::default(),
    }
}

fn server_item(action: &ServerAction, workspace: &Workspace, cx: &App) -> Item {
    let ServerAction {
        name,
        title,
        description,
        category,
        keywords,
        ..
    } = action;
    let item = Item::new(format!("{ACTION}{name}"), title.clone())
        .keywords(format!("{keywords} {category} {description} {name}"));
    let call = call(name);
    let item = match actions::shortcut(call.clone(), cx) {
        Some(keys) => item.shortcut(keys),
        None => item,
    };
    let item = match arguments::Arguments::of(&call, cx) {
        Some(_) => item.opens_page(),
        None => item,
    };
    match actions::missing(name, workspace, cx) {
        Some(why) => item.disabled(why),
        None => item,
    }
}

fn sessions(workspace: &Workspace, cx: &App) -> Vec<Item> {
    if workspace.is_for_one_tab() {
        return Vec::new();
    }
    let mut items = Vec::new();
    for core in hosts::cores(cx) {
        let core = core.read(cx);
        let sessions = core.state().sessions.iter();
        items.extend(sessions.map(|session| go_to::session_item(core, session, workspace, cx)));
    }
    items
}
