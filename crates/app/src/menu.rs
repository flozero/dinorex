//! The menu of a tab, of a session or of a pane. Its lines are actions of `actions/list.rs`, or of
//! the kind of block.

mod sessions;

use crate::actions::{self, Call};
use crate::files;
use crate::hosts::{self, HostFilter, HostId};
use crate::keymap::ServerAction;
use crate::remote;
use crate::workspace::{Named, Workspace};
use dinorex_term_view::Target;
use dinorex_ui::settings::list::{self, Control};
use dinorex_ui::{
    ActivityGrouping, Choice, Elevation, Icon, Settings, TextRole, Theme, Themes, Typography,
    listed, popup, toggle_listed,
};
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Hsla, KeyDownEvent, MouseButton,
    MouseMoveEvent, Pixels, Point, SharedString, Stateful, Window, anchored, div, prelude::*, px,
};
use rex_client::{SessionId, WindowId};
use sessions::SessionList;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Action {
        call: Call,
        /// It can be shorter than the title of the action: the menu says what it is about.
        label: SharedString,
        /// For the actions of a block only: its keys are its own.
        shortcut: Option<SharedString>,
        enabled: bool,
    },
    /// The menu stays open, to choose several.
    Tick {
        call: Call,
        label: SharedString,
        ticked: bool,
        enabled: bool,
    },
    /// Opens the list of the other sessions beside the menu.
    MoveToSession {
        enabled: bool,
    },
    Line,
}

impl Item {
    fn can_be_chosen(&self) -> bool {
        match self {
            Self::Action { enabled, .. }
            | Self::Tick { enabled, .. }
            | Self::MoveToSession { enabled } => *enabled,
            Self::Line => false,
        }
    }
}

/// The lines of a menu. The workspace must know what the menu is about already.
struct Items<'a> {
    workspace: &'a Workspace,
    cx: &'a App,
}

impl Items<'_> {
    fn item(&self, call: impl Into<Call>, label: impl Into<SharedString>) -> Item {
        let call = call.into();
        Item::Action {
            label: label.into(),
            shortcut: None,
            enabled: actions::why_not(&call, self.workspace, self.cx).is_none(),
            call,
        }
    }

    /// What the block of the pane can do. When that is a lot, only what fits in a menu.
    fn of_block(&self) -> Vec<Item> {
        const FEW: usize = 4;
        let all = remote::block_actions(self.workspace, self.cx);
        let is_main = |action: &&&ServerAction| MAIN_BLOCK_ACTIONS.contains(&&*action.name);
        let shown: Vec<_> = match all.len() <= FEW {
            true => all.iter().collect(),
            false => all.iter().filter(is_main).collect(),
        };
        let mut items: Vec<_> = shown.iter().map(|action| self.block_item(action)).collect();
        if shown.len() < all.len() {
            items.push(self.item("dinorex.block.actions", "More Actions…"));
        }
        items
    }

    fn block_item(&self, action: &ServerAction) -> Item {
        let call = Call {
            name: action.name.clone().into(),
            args: Default::default(),
        };
        Item::Action {
            label: action.title.clone().into(),
            shortcut: actions::shortcut(call.clone(), self.cx),
            enabled: actions::why_not(&call, self.workspace, self.cx).is_none(),
            call,
        }
    }
}

/// The ones to show for the blocks that can do a lot.
const MAIN_BLOCK_ACTIONS: [&str; 7] = [
    "com.superlogical.fs.copy_path",
    "com.superlogical.fs.rename",
    "com.superlogical.fs.toggle_hidden",
    "com.superlogical.viewer.filter",
    "com.superlogical.viewer.toggle_line_numbers",
    "com.superlogical.viewer.toggle_wrap",
    "com.superlogical.viewer.reload",
];

/// The first lines of the menu of a terminal. The link is the one under the pointer.
pub fn text_items(link: Option<&Target>, workspace: &Workspace, cx: &App) -> Vec<Item> {
    let menu = Items { workspace, cx };
    let mut items = Vec::new();
    if let Some(link) = link {
        items.push(menu.item("dinorex.link.open", "Open Link"));
        if !matches!(link, Target::App(_)) {
            items.push(menu.item("dinorex.link.look", "Quick Look"));
        }
        if let Target::File { .. } = link {
            items.push(menu.item("dinorex.link.open_in_pane", "Open in Pane"));
            let is_here = files::same_computer(&Default::default(), workspace, cx).is_some();
            items.push(match is_here {
                true => menu.item("dinorex.link.reveal", "Show in File Manager"),
                false => menu.item("dinorex.link.download", "Download"),
            });
        }
        items.push(menu.item("dinorex.link.copy", "Copy Link"));
        items.push(Item::Line);
    }
    items.push(menu.item("pane.copy", "Copy"));
    items.push(menu.item("pane.paste", "Paste"));
    items.push(Item::Line);
    items
}

/// The menu of the button of the activity.
pub fn activity_items(workspace: &Workspace, cx: &App) -> Vec<Item> {
    let menu = Items { workspace, cx };
    let settings = Settings::get(cx);
    let idle = match settings.idle_in_activity {
        true => "Hide Idle Processes",
        false => "Show Idle Processes",
    };
    let group = match settings.activity_grouping {
        ActivityGrouping::Priority => {
            menu.item("client.sidebar.activity.by_session", "Group by Session")
        }
        ActivityGrouping::Session => {
            menu.item("client.sidebar.activity.by_priority", "Group by Priority")
        }
    };
    vec![
        group,
        menu.item("dinorex.activity.idle", idle),
        Item::Line,
        menu.item("dinorex.activity.clear", "Clear Activity"),
    ]
}

/// The menu of the heading of a host.
pub fn host_items(host: &HostId, workspace: &Workspace, cx: &App) -> Vec<Item> {
    let menu = Items { workspace, cx };
    let item = |name, label| menu.item(name, label);
    let filter = match workspace.host_filter {
        HostFilter::All => "Show Only This Host",
        _ => "Show All Hosts",
    };
    let mut items = vec![
        item("session.new.on_host", "New Session"),
        item("dinorex.sidebar.one_host.toggle", filter),
    ];
    let Some(found) = hosts::get(host, cx).filter(|host| !host.is_here()) else {
        items.push(item("client.host.add", "Add Remote Host…"));
        return items;
    };
    let status = hosts::status(found, cx);
    items.push(Item::Line);
    if status.needs_user() || status.can_retry() {
        items.push(item("dinorex.host.show", "Show Details…"));
        items.push(item("dinorex.host.retry", "Try Again"));
    }
    items.push(match found.core.is_some() {
        true => item("client.host.disconnect", "Disconnect"),
        false => item("client.host.connect", "Connect"),
    });
    items.extend([
        Item::Line,
        item("dinorex.host.move_up", "Move Host Up"),
        item("dinorex.host.move_down", "Move Host Down"),
        Item::Line,
        item("dinorex.host.edit", "Edit Host…"),
        item("client.host.remove", "Remove Host…"),
    ]);
    items
}

/// The hosts to show in the sidebar.
pub fn filter_items(workspace: &Workspace, cx: &App) -> Vec<Item> {
    let (filter, current) = (&workspace.host_filter, workspace.host(cx));
    let tick = |call: Call, label: SharedString, ticked, enabled| Item::Tick {
        call,
        label,
        ticked,
        enabled,
    };
    let all = *filter == HostFilter::All;
    let online = *filter == HostFilter::Online;
    let mut items = vec![
        tick(
            "dinorex.sidebar.hosts.all".into(),
            "All Hosts".into(),
            all,
            true,
        ),
        tick(
            "dinorex.sidebar.hosts.online".into(),
            "Online Hosts".into(),
            online,
            true,
        ),
        Item::Line,
    ];
    items.extend(hosts::list(cx).iter().map(|host| {
        let call = Call::from("dinorex.sidebar.hosts.choose").with("host", host.id.to_string());
        let ticked = filter.takes(host, current, cx);
        // The one of the window always stays.
        tick(call, host.name(), ticked, host.id != *current)
    }));
    items
}

/// The menu of a row of the settings.
pub fn setting_items(setting: &'static str, workspace: &Workspace, cx: &App) -> Vec<Item> {
    let menu = Items { workspace, cx };
    let copy = Call::from("dinorex.settings.copy_link").with("page", setting);
    vec![menu.item(copy, "Copy Link")]
}

/// The menu of the sample of a theme. Only the ones of the user can change.
pub fn theme_items(theme: &str, workspace: &Workspace, cx: &App) -> Vec<Item> {
    let menu = Items { workspace, cx };
    let item = |action: &'static str, label: &'static str| {
        menu.item(Call::from(action).with("name", theme), label)
    };
    let copy = item("dinorex.theme.copy", "Edit a Copy…");
    let theme = Themes::get(cx).find(theme);
    match theme.is_some_and(|theme| theme.file.is_some()) {
        true => vec![
            item("dinorex.theme.edit", "Edit…"),
            copy,
            Item::Line,
            item("dinorex.theme.remove", "Remove…"),
        ],
        false => vec![copy],
    }
}

/// The menu of a button: hides it, or shows the hidden ones of its setting again.
pub fn button_items(
    setting: &'static str,
    button: &'static str,
    workspace: &Workspace,
    cx: &App,
) -> Vec<Item> {
    let menu = Items { workspace, cx };
    let Some((choices, hidden)) = list::find(setting).and_then(|setting| {
        let hidden = setting.value(Settings::get(cx))?;
        match setting.control {
            Control::Buttons(choices) => Some((choices, hidden)),
            _ => None,
        }
    }) else {
        return Vec::new();
    };
    let hidden = hidden.as_str().unwrap_or_default();
    let toggle = |verb: &str, choice: &Choice| {
        let call = Call {
            name: format!("client.setting.{setting}").into(),
            args: Default::default(),
        };
        let call = call.with("value", toggle_listed(hidden, choice.name));
        menu.item(call, format!("{verb} {}", choice.label))
    };
    let this = choices.iter().filter(|choice| choice.name == button);
    let mut items: Vec<_> = this.map(|choice| toggle("Hide", choice)).collect();
    let is_hidden = |choice: &&Choice| listed(hidden).any(|name| name == choice.name);
    items.extend(
        choices
            .iter()
            .filter(is_hidden)
            .map(|it| toggle("Show", it)),
    );
    let customize = Call::from("client.settings").with("page", setting);
    items.extend([Item::Line, menu.item(customize, "Customize…")]);
    items
}

/// The menu of this tab, session or pane.
pub fn items(about: &Named, workspace: &Workspace, cx: &App) -> Vec<Item> {
    let menu = Items { workspace, cx };
    let item = |name: &'static str, label: &'static str| menu.item(name, label);
    match about {
        Named::Pane(session, block) => {
            let session = workspace.find(session, cx);
            let tab = session
                .as_ref()
                .and_then(|session| session.window_of(block));
            let is_zoomed = tab.is_some_and(|tab| tab.is_zoomed(block));
            let floats = tab.is_some_and(|tab| tab.floats(block));
            let zoom = match is_zoomed {
                true => "Restore Pane",
                false => "Zoom Pane",
            };
            let mut items = vec![item("pane.rename", "Rename Pane")];
            items.extend(menu.of_block());
            items.extend([
                Item::Line,
                item("pane.split.right", "Split Right"),
                item("pane.split.down", "Split Down"),
                Item::Line,
                item(
                    "pane.float",
                    if floats { "Dock Pane" } else { "Float Pane" },
                ),
                item("pane.zoom", zoom),
            ]);
            if floats {
                items.push(item("pane.minimize_floating", "Minimize"));
            }
            items.extend([
                item("pane.move_to_new_tab", "Move Pane to New Tab"),
                Item::Line,
                item("pane.close", "Close Pane"),
            ]);
            items
        }
        Named::Tab(_, tab) if workspace.is_elsewhere(tab, cx) => vec![
            item("dinorex.tab.go_to_window", "Go to Window"),
            item("dinorex.tab.restore", "Restore Tab"),
            Item::Line,
            item("client.tab.rename", "Rename Tab"),
            item("client.tab.move.backward", "Move Tab Backward"),
            item("client.tab.move.forward", "Move Tab Forward"),
            Item::Line,
            item("client.tab.close", "Close Tab"),
        ],
        Named::Tab(_, tab) => vec![
            item("client.tab.new", "New Tab"),
            item("client.tab.rename", "Rename Tab"),
            Item::Line,
            read_item(&menu),
            item("client.tab.mute", mute_label(tab, workspace, cx)),
            Item::Line,
            item("client.tab.move.backward", "Move Tab Backward"),
            item("client.tab.move.forward", "Move Tab Forward"),
            Item::MoveToSession {
                enabled: {
                    let next = Call::from("client.tab.move_to_next_session");
                    actions::why_not(&next, workspace, cx).is_none()
                },
            },
            item("dinorex.tab.merge", "Move into Current Tab"),
            item("client.tab.move_to_new_window", "Move Tab to New Window"),
            Item::Line,
            item("dinorex.tab.copy_link", "Copy Tab Link"),
            Item::Line,
            item("client.tab.close", "Close Tab"),
            item("client.tab.close_others", "Close Other Tabs"),
        ],
        Named::Session(session) => {
            let mut items = vec![
                item("client.tab.new", "New Tab"),
                item("session.new", "New Session"),
                item("session.rename", "Rename Session"),
                Item::Line,
                item("dinorex.session.move_up", "Move Session Up"),
                item("dinorex.session.move_down", "Move Session Down"),
                Item::Line,
            ];
            if Settings::get(cx).toolbar_placement.is_sidebar() {
                items.extend([
                    match workspace.is_collapsed(session, cx) {
                        true => item("session.expand", "Expand Session"),
                        false => item("session.collapse", "Collapse Session"),
                    },
                    item("session.collapse_others", "Collapse Other Sessions"),
                    item("dinorex.session.expand_all", "Expand All Sessions"),
                    Item::Line,
                ]);
            }
            items.extend([
                item("dinorex.session.copy_link", "Copy Session Link"),
                Item::Line,
                item("session.close", "Close Session"),
                Item::Line,
                item("client.settings", "Settings…"),
            ]);
            items
        }
    }
}

/// Read or unread: what the panes are not.
fn read_item(menu: &Items) -> Item {
    let is_read = actions::why_not(&"dinorex.tab.read".into(), menu.workspace, menu.cx).is_some();
    match is_read {
        true => menu.item("client.tab.unread", "Mark as Unread"),
        false => menu.item("dinorex.tab.read", "Mark as Read"),
    }
}

fn mute_label(tab: &WindowId, workspace: &Workspace, cx: &App) -> &'static str {
    match workspace.core().read(cx).marks().is_muted(tab) {
        true => "Unmute Tab",
        false => "Mute Tab",
    }
}

pub struct Menu {
    workspace: Entity<Workspace>,
    items: Vec<Item>,
    position: Point<Pixels>,
    selected: Option<usize>,
    /// The list of sessions beside the menu.
    pub(super) sessions: SessionList,
    /// Where the mouse was at its last move.
    pointer_x: Pixels,
    focus: FocusHandle,
    opened: Instant,
}

impl Menu {
    /// `sessions`: the ones that the tabs can go to.
    pub fn new(
        workspace: Entity<Workspace>,
        items: Vec<Item>,
        sessions: Vec<(SessionId, SharedString)>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            workspace,
            items,
            position,
            selected: None,
            sessions: SessionList::new(sessions),
            pointer_x: position.x,
            focus,
            opened: Instant::now(),
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if self.sessions.key(key) {
            // The list has the arrows until it is left.
        } else {
            match key {
                "escape" => self.close(window, cx),
                "down" => self.select(step(&self.items, self.selected, true)),
                "up" => self.select(step(&self.items, self.selected, false)),
                "right" if self.is_on_sessions() => self.sessions.enter(),
                "enter" | "space" => self.run(window, cx),
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace
            .update(cx, |workspace, cx| workspace.close_popup(window, cx));
    }

    fn is_on_sessions(&self) -> bool {
        let selected = self.selected.and_then(|index| self.items.get(index));
        matches!(selected, Some(Item::MoveToSession { enabled: true }))
    }

    fn select(&mut self, index: Option<usize>) {
        self.selected = index;
        self.sessions.close();
    }

    /// The mouse is on this line. On its way to the open list, it can cross other lines.
    fn point_at(&mut self, index: usize, x: Pixels, window: &Window, cx: &mut Context<Self>) {
        let moved = x - std::mem::replace(&mut self.pointer_x, x);
        let goes_to_list = match self.sessions_are_on_left(window) {
            true => moved < px(0.),
            false => moved > px(0.),
        };
        if self.selected == Some(index) || (self.sessions.is_open() && goes_to_list) {
            return;
        }
        self.select(Some(index));
        if self.is_on_sessions() {
            self.sessions.open();
        }
        cx.notify();
    }

    /// Beside the menu, where there is more room.
    fn sessions_are_on_left(&self, window: &Window) -> bool {
        self.position.x > window.viewport_size().width / 2.
    }

    pub(super) fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.sessions.chosen().cloned();
        let selected = self.selected.and_then(|index| self.items.get(index));
        if let Some(Item::Tick {
            call,
            enabled: true,
            ..
        }) = selected
        {
            let call = call.clone();
            self.items = self.workspace.update(cx, |workspace, cx| {
                drop(actions::perform(workspace, &call, window, cx));
                filter_items(workspace, cx)
            });
            return cx.notify();
        }
        let action = match selected {
            Some(Item::Action {
                call,
                enabled: true,
                ..
            }) => Some(call.clone()),
            _ => None,
        };
        if self.is_on_sessions() && session.is_none() {
            self.sessions.enter();
            return cx.notify();
        }
        self.workspace.update(cx, |workspace, cx| {
            // The action is about the tab of the menu, so it runs before the menu forgets it.
            match (session, action) {
                (Some(to), _) => {
                    if let Some((from, tabs)) = workspace.current_tabs(cx) {
                        workspace.send_tabs_to(from, tabs, &to, cx);
                    }
                }
                // What it needs was there when the menu opened. If it has gone, nothing happens.
                (None, Some(call)) => drop(actions::perform(workspace, &call, window, cx)),
                (None, None) => return,
            }
            workspace.close_menu(window, cx);
        });
    }

    fn row(
        &self,
        index: usize,
        item: &Item,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (title, shortcut) = match item {
            Item::Line => {
                return div()
                    .h(px(1.))
                    .mx(px(9.))
                    .my(px(5.))
                    .bg(Theme::get(cx).surfaces.popup_divider)
                    .into_any_element();
            }
            Item::Action {
                label, shortcut, ..
            } => (label.clone(), shortcut.clone()),
            Item::Tick { label, .. } => (label.clone(), None),
            Item::MoveToSession { .. } => ("Move to Session".into(), None),
        };
        let enabled = item.can_be_chosen();
        let selected = self.selected == Some(index) && enabled;
        let has_list = matches!(item, Item::MoveToSession { .. });
        let tick = match item {
            Item::Tick { ticked, .. } => Some(*ticked),
            _ => None,
        };
        let list = (has_list && selected && self.sessions.is_open())
            .then(|| self.session_list(self.sessions_are_on_left(window), window, cx));
        line(index, selected, enabled, cx)
            .relative()
            .on_mouse_move(
                cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                    this.point_at(index, event.position.x, window, cx)
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.run(window, cx)),
            )
            // The press that opens the menu can end on a line of it.
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| {
                    const HELD: Duration = Duration::from_millis(250);
                    if this.opened.elapsed() > HELD {
                        this.run(window, cx);
                    }
                }),
            )
            .children(tick.map(|ticked| {
                let color = line_color(selected, enabled, cx);
                let mark = ticked.then(|| Icon::Check.view(px(12.)).text_color(color));
                div().flex_none().w(px(18.)).children(mark)
            }))
            .child(title)
            .children(shortcut.map(|keys| {
                let color = line_color(selected, enabled, cx);
                let keys = div()
                    .text_color(color.opacity(SHORTCUT_OPACITY))
                    .child(keys);
                div().flex_1().flex().justify_end().pl(px(24.)).child(keys)
            }))
            .when(has_list, |row| {
                let chevron = Icon::ChevronRight.view(px(10.));
                let color = line_color(selected, enabled, cx);
                row.justify_between()
                    .gap(px(16.))
                    .child(chevron.text_color(color))
            })
            .children(list)
            .into_any_element()
    }
}

const SHORTCUT_OPACITY: f32 = 0.6;

fn line_color(selected: bool, enabled: bool, cx: &App) -> Hsla {
    let surfaces = &Theme::get(cx).surfaces;
    match (selected, enabled) {
        (true, _) => surfaces.on_selection,
        (false, true) => surfaces.text,
        (false, false) => surfaces.text_tertiary,
    }
}

/// What can be chosen in a menu.
fn line(index: usize, selected: bool, enabled: bool, cx: &App) -> Stateful<Div> {
    let fill = Theme::get(cx).surfaces.selection;
    div()
        .id(index)
        .flex()
        .flex_none()
        .items_center()
        .h(px(24.))
        .px(px(10.))
        .rounded(px(7.))
        .text_role(TextRole::Row)
        .text_color(line_color(selected, enabled, cx))
        .when(selected, |row| row.bg(fill))
}

/// The box around the lines.
fn frame(window: &Window, cx: &App) -> Div {
    popup(Elevation::Popup, window, cx)
        .occlude()
        .rounded(px(12.))
        .min_w(px(125.))
        .p(px(5.))
}

/// The next line that can be chosen.
fn step(items: &[Item], from: Option<usize>, forward: bool) -> Option<usize> {
    let count = items.len();
    let start = from.unwrap_or(if forward { count - 1 } else { 0 });
    let places = (1..=count).map(|distance| match forward {
        true => (start + distance) % count,
        false => (start + count - distance) % count,
    });
    places
        .into_iter()
        .find(|index| items[*index].can_be_chosen())
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| self.row(index, item, window, cx))
            .collect();
        let menu = frame(window, cx)
            .id("menu")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                // A key also ends the hover, and it may be the one that selects a line.
                if !hovered && !this.sessions.is_open() && !window.last_input_was_keyboard() {
                    this.selected = None;
                    cx.notify();
                }
            }))
            .children(rows);
        anchored()
            .position(self.position)
            .snap_to_window_with_margin(px(8.))
            .child(menu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_skip_lines_and_what_is_disabled() {
        let item = |enabled| Item::Action {
            call: "client.tab.new".into(),
            label: "New Tab".into(),
            shortcut: None,
            enabled,
        };
        let items = [item(true), Item::Line, item(false), item(true)];
        assert_eq!(step(&items, None, true), Some(0));
        assert_eq!(step(&items, Some(0), true), Some(3));
        assert_eq!(step(&items, Some(3), true), Some(0));
        assert_eq!(step(&items, None, false), Some(3));
        assert_eq!(step(&items, Some(3), false), Some(0));
        assert_eq!(step(&[item(false)], None, true), None);
    }
}
