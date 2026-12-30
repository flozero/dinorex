//! What the actions of the list do, when it takes more than a line, and why some cannot act.

use super::{Args, copy_mode};
use crate::core::Core;
use crate::failure;
use crate::files;
use crate::hosts::{self, HERE};
use crate::keymap::{self, Key};
use crate::palette::{Commands, GoToFolder, PaneToTab, SettingPage, TabToSession};
use crate::panes::split_around;
use crate::remote;
use crate::rex_link::RexLink;
use crate::settings::{self, Route, Screen, theme_setting};
use crate::workspace::{Named, Workspace, side};
use dinorex_term_view::TerminalView;
use dinorex_ui::settings::{ShownWhen, list};
use dinorex_ui::themes::{ThemeFile, has_ghostty_config};
use dinorex_ui::{ColorScheme, Notice, NoticeKind, Settings, Theme, Themes, update_settings};
use gpui::{App, ClipboardItem, Context, Focusable, SharedString, Window};
use rex_client::{BlockId, SessionId, Toward, WindowId};
use serde_json::json;

type Cx<'a, 'b> = &'a mut Context<'b, Workspace>;
type WhyNot = Option<&'static str>;

// App

pub fn toggle_palette(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    let button = w.openers.commands.clone();
    w.toggle_page(Commands::default(), Some(button), window, cx);
}

/// The computer of the first server: another one than this one with `--remote`.
fn its_computer(cx: &App) -> SharedString {
    match hosts::here(cx).is_some_and(|here| here.read(cx).is_same_computer()) {
        true => "this computer".into(),
        false => hosts::name_of(&HERE, cx),
    }
}

fn all_stops(cx: &App) -> String {
    let computer = its_computer(cx);
    format!("Every program running in the sessions of {computer} will stop.")
}

/// The one of this computer, whatever host the window shows.
pub fn restart_server(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    let core = hosts::here(cx).unwrap_or(w.core()).clone();
    if !core.read(cx).state().is_connected() {
        w.go_to_host(&HERE, window, cx);
        return core.update(cx, |core, cx| core.ask_restart(true, cx));
    }
    let restart = move |_: &mut Window, cx: &mut App| core.update(cx, Core::restart_server);
    let notice = Notice::new(NoticeKind::Warning, "Restart the Rex Server?")
        .detail(all_stops(cx))
        .button("Restart", restart)
        .about("restart");
    w.notify(notice, cx);
}

/// The one of this computer too. Nothing starts it again by itself.
pub fn stop_server(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    let core = hosts::here(cx).unwrap_or(w.core()).clone();
    let stop = move |_: &mut Window, cx: &mut App| core.update(cx, Core::stop_server);
    let notice = Notice::new(NoticeKind::Warning, "Stop the Rex Server?")
        .detail(all_stops(cx))
        .button("Stop", stop)
        .about("restart");
    w.notify(notice, cx);
}

pub fn cannot_stop(_: &Args, _: &Workspace, cx: &App) -> WhyNot {
    let here = hosts::here(cx);
    let is_on = here.is_some_and(|here| here.read(cx).state().is_connected());
    (!is_on).then_some("The Rex server that dinorex was started for is not connected.")
}

pub const DOCUMENTATION: &str = "https://www.superlogical.com/rex/docs";

/// The system opens it: a file or a program must not start that way.
pub fn no_address(args: &Args, _: &Workspace, _: &App) -> WhyNot {
    const KINDS: [&str; 3] = ["http://", "https://", "mailto:"];
    let url = args.text("url").unwrap_or_default();
    if RexLink::is_one(url) {
        let is_known = RexLink::read(url).is_some();
        return (!is_known).then_some("dinorex does not know this place.");
    }
    let url = url.to_lowercase();
    let is_address = KINDS.iter().any(|kind| url.starts_with(kind));
    (!is_address).then_some("Only web and mail addresses can be opened.")
}

pub fn open_url(w: &mut Workspace, args: &Args, window: &mut Window, cx: Cx) {
    let url = args.text("url").unwrap_or_default();
    match RexLink::read(url) {
        // It is a place of this computer.
        Some(link) => w.on_host(&HERE, window, cx, |w, window, cx| {
            w.open_rex_link(link, window, cx)
        }),
        None => cx.open_url(url),
    }
}

pub fn copy_session_link(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    if let Some(session) = w.current_session() {
        copy_link(RexLink::Session(session), cx);
    }
}

pub fn copy_tab_link(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    if let Some((_, tab)) = w.current_tab(cx) {
        copy_link(RexLink::Tab(tab), cx);
    }
}

pub fn copy_settings_link(_: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    let name = args.text("page").unwrap_or_default();
    copy_link(RexLink::Settings(name.to_owned()), cx);
}

fn copy_link(link: RexLink, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(link.to_string()));
}

pub fn copy_version(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    let state = w.core().read(cx).state();
    let server = state.server.as_ref();
    let server = server.map_or("not connected".to_owned(), |server| {
        server.api_revision.to_string()
    });
    let text = format!(
        "dinorex {}\nRex API {}\nRex server API {server}",
        env!("CARGO_PKG_VERSION"),
        rex_client::API_REVISION,
    );
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

// Settings

pub fn no_such_page(args: &Args, _: &Workspace, _: &App) -> WhyNot {
    let is_wrong = args
        .text("page")
        .is_some_and(|name| Route::named(name).is_none());
    is_wrong.then_some("There is no such page or setting.")
}

/// Without a page, as on the Mac: where the user was.
pub fn open_settings(w: &mut Workspace, args: &Args, window: &mut Window, cx: Cx) {
    match args.text("page").and_then(Route::named) {
        Some(route) => w.open_settings(Some(route), window, cx),
        None => w.toggle_settings(window, cx),
    }
}

pub fn no_such_theme(args: &Args, _: &Workspace, cx: &App) -> WhyNot {
    let is_wrong = args
        .text("name")
        .is_some_and(|name| Themes::get(cx).find(name).is_none());
    is_wrong.then_some("There is no such theme.")
}

/// For the menu of a theme, on the page of the settings.
pub fn with_theme(
    w: &mut Workspace,
    args: &Args,
    cx: Cx,
    act: impl FnOnce(&mut Screen, ThemeFile, &mut Context<Screen>),
) {
    let name = args.text("name").unwrap_or_default();
    let theme = Themes::get(cx).find(name).cloned();
    if let (Some(screen), Some(theme)) = (w.settings().cloned(), theme) {
        screen.update(cx, |screen, cx| act(screen, theme, cx));
    }
}

/// What is always on screen has nothing to reveal.
pub fn no_hidden_toolbar(_: &Args, w: &Workspace, cx: &App) -> WhyNot {
    let is_shown = w.toolbar_shown(cx) == ShownWhen::Always;
    is_shown.then_some("The toolbar is always shown.")
}

pub fn no_hidden_header(_: &Args, _: &Workspace, cx: &App) -> WhyNot {
    let is_shown = Settings::get(cx).pane_headers == ShownWhen::Always;
    is_shown.then_some("The pane headers are always shown.")
}

/// For light or for dark, as the window is now.
pub fn change_theme(w: &mut Workspace, args: &Args, window: &mut Window, cx: Cx) {
    let Some(setting) = list::find(theme_setting(Theme::get(cx).dark)) else {
        return;
    };
    if let Some(name) = args.text("name") {
        settings::change(setting, name, cx);
    } else if let Some(page) = SettingPage::of(setting, cx) {
        w.toggle_page(page, None, window, cx);
    }
}

pub fn no_ghostty() -> WhyNot {
    (!has_ghostty_config()).then_some("Ghostty has no settings on this computer.")
}

pub fn bring_ghostty(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    w.open_settings(Route::named("themes"), window, cx);
    if let Some(screen) = w.settings().cloned() {
        screen.update(cx, |screen, cx| screen.read_ghostty(window, cx));
    }
}

pub fn import_theme(_: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    let path = args.text("path").unwrap_or_default();
    let imported = settings::import_theme(path.into(), cx);
    cx.spawn(async move |_, cx| {
        if let Err(problem) = imported.await {
            let notice = Notice::new(NoticeKind::Error, "Theme Not Imported").detail(problem);
            cx.update(|cx| crate::shell::notify(notice, cx));
        }
    })
    .detach();
}

pub fn switch_mode(_: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    let dark = match args.text("mode") {
        Some("light") => false,
        Some("dark") => true,
        _ => !Theme::get(cx).dark,
    };
    update_settings(cx, |settings| {
        settings.color_scheme = match dark {
            true => ColorScheme::Dark,
            false => ColorScheme::Light,
        }
    });
}

pub fn no_config(cx: &App) -> WhyNot {
    let path = keymap::get(cx).config_path();
    path.is_none()
        .then_some("The server did not say where it is.")
}

pub fn copy_config_path(_: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    if let Some(path) = keymap::get(cx).config_path() {
        let path = path.display().to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(path));
    }
}

/// The server tells every app that the shortcuts have changed.
pub fn reload_config(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    let rex = w.core().read(cx).rex();
    let reload = rex.call("server.config_reload", json!({}));
    cx.spawn(async move |_, cx| {
        if let Err(error) = reload.await {
            cx.update(|cx| failure::tell(&error, cx));
        }
    })
    .detach();
}

// Activity

/// The tab of the arguments, else the current one.
fn named_tab(w: &Workspace, args: &Args, cx: &App) -> Option<WindowId> {
    let current = || w.current_tab(cx).map(|(_, tab)| tab);
    args.text("window_id").map(WindowId::new).or_else(current)
}

/// Without argument, it goes from one to the other.
pub fn mute_tab(w: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    let Some(tab) = named_tab(w, args, cx) else {
        return;
    };
    w.core().clone().update(cx, |core, cx| {
        let muted = args.yes("muted").unwrap_or(!core.marks().is_muted(&tab));
        core.mark(cx, |marks| marks.set_muted(&tab, muted));
    });
}

/// Without argument, it goes from one to the other.
pub fn mark_unread(w: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    let panes = match (args.text("block_id"), args.text("window_id")) {
        (Some(pane), _) => vec![BlockId::new(pane)],
        (None, Some(tab)) => panes_of(w, &WindowId::new(tab), cx),
        (None, None) => w.panes_to_mark(cx),
    };
    let unread = args.yes("unread").unwrap_or(!w.has_unread(&panes, cx));
    w.mark_unread(&panes, unread, cx);
}

/// A script can name a tab or a pane of any session.
pub fn no_such_place(args: &Args, w: &Workspace, cx: &App) -> WhyNot {
    let sessions = &w.core().read(cx).state().sessions;
    let has_tab = |tab| {
        sessions
            .iter()
            .any(|session| session.window(&tab).is_some())
    };
    let has_pane = |pane| {
        sessions
            .iter()
            .any(|session| session.block(&pane).is_some())
    };
    if args
        .text("window_id")
        .is_some_and(|tab| !has_tab(WindowId::new(tab)))
    {
        return Some("There is no such tab.");
    }
    let is_gone = args
        .text("block_id")
        .is_some_and(|pane| !has_pane(BlockId::new(pane)));
    is_gone.then_some("There is no such pane.")
}

fn panes_of(w: &Workspace, tab: &WindowId, cx: &App) -> Vec<BlockId> {
    let mut sessions = w.core().read(cx).state().sessions.iter();
    let tab = sessions.find_map(|session| session.window(tab));
    let panes = tab.into_iter().flat_map(|tab| tab.blocks());
    panes.map(|pane| pane.id.clone()).collect()
}

pub fn nothing_unread(w: &Workspace, cx: &App) -> WhyNot {
    let has_unread = w.has_unread(&w.panes_to_mark(cx), cx);
    (!has_unread).then_some("There is nothing to mark as read.")
}

pub fn nothing_waits(w: &Workspace, cx: &App) -> WhyNot {
    let waits = w.core().read(cx).wants_attention();
    (!waits).then_some("Nothing waits for you.")
}

// Sessions

/// The session of the arguments, else the current one.
fn session(w: &Workspace, args: &Args) -> Option<SessionId> {
    let named = args.text("session_id").map(SessionId::new);
    named.or_else(|| w.current_session())
}

pub fn no_such_session(args: &Args, w: &Workspace, cx: &App) -> WhyNot {
    let session = args.text("session_id").map(SessionId::new)?;
    let Some(session) = w.find(&session, cx) else {
        return Some("There is no such session.");
    };
    let mut tabs = session.windows.iter();
    let tab = args.text("window_id")?;
    let is_there = tabs.any(|other| other.id.as_str() == tab);
    (!is_there).then_some("There is no such tab in the session.")
}

pub fn select_session(w: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    let Some(session) = session(w, args) else {
        return;
    };
    match args.text("window_id") {
        Some(tab) => w.go_to(&session, &rex_client::WindowId::new(tab), cx),
        None => w.show_session(&session, cx),
    }
}

pub fn rename_session(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    if let Some(session) = w.current_session() {
        w.start_rename(Named::Session(session), window, cx);
    }
}

pub fn collapse(w: &mut Workspace, args: &Args, collapsed: bool, cx: Cx) {
    if let Some(session) = session(w, args) {
        w.set_collapsed(&session, collapsed, cx);
    }
}

pub fn collapse_others(w: &mut Workspace, args: &Args, collapsed: bool, cx: Cx) {
    let session = session(w, args);
    w.collapse_others(session.as_ref(), collapsed, cx);
}

pub fn no_room_for_session(w: &Workspace, forward: bool, cx: &App) -> WhyNot {
    let sessions = &w.core().read(cx).state().sessions;
    let (end, why_not) = match forward {
        true => (sessions.last(), "It is already the last session."),
        false => (sessions.first(), "It is already the first session."),
    };
    let current = w.current_session();
    (end.map(|end| &end.id) == current.as_ref()).then_some(why_not)
}

// Tabs

pub fn move_tab_to_session(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    if let Some(page) = TabToSession::new(w, cx) {
        w.open_page(page, window, cx);
    }
}

pub fn new_tab(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    match w.current_session() {
        Some(session) => w.new_tab(&session, cx),
        None => w.new_session(None, cx),
    }
}

pub fn rename_tab(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    if let Some((session, tab)) = w.current_tab(cx) {
        w.start_rename(Named::Tab(session, tab), window, cx);
    }
}

pub fn no_such_tab(args: &Args, w: &Workspace, cx: &App) -> WhyNot {
    let found = w.tab_at(args.whole("index")?, cx);
    found.is_none().then_some("There is no such tab.")
}

pub fn go_to_tab(w: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    let index = args.whole("index");
    if let Some((session, tab)) = index.and_then(|index| w.tab_at(index, cx)) {
        w.go_to(&session, &tab, cx);
    }
}

pub fn is_forward(args: &Args) -> bool {
    args.text("direction") == Some("forward")
}

pub fn nothing_to_merge(_: &Args, w: &Workspace, cx: &App) -> WhyNot {
    let is_none = w.tabs_to_merge(cx).is_none();
    is_none.then_some("There is no other tab to move.")
}

pub fn not_elsewhere(_: &Args, w: &Workspace, cx: &App) -> WhyNot {
    let is_here = |(_, tab)| !w.is_elsewhere(&tab, cx);
    let is_here = w.current_tab(cx).is_some_and(is_here);
    is_here.then_some("The tab is not in another window.")
}

// Panes

/// Without a side, cuts the longer one.
pub fn split(w: &mut Workspace, toward: Option<Toward>, cx: Cx) {
    w.with_pane(cx, |w, session, block, cx| match toward {
        Some(toward) => w.split(session, block, toward, cx),
        None => w.split_best_fit(session, block, cx),
    });
}

pub fn focus(w: &mut Workspace, args: &Args, cx: Cx) {
    if let Some(toward) = args.direction() {
        w.focus_toward(toward, args.yes("wrap").unwrap_or(true), cx);
    }
}

/// For Focus Pane, that goes around at the edge unless it is told not to.
pub fn no_way_to_go(args: &Args, w: &Workspace, cx: &App) -> WhyNot {
    match args.yes("wrap") {
        Some(false) => no_neighbour(args, w, cx),
        _ => None,
    }
}

pub fn no_neighbour(args: &Args, w: &Workspace, cx: &App) -> WhyNot {
    let (session, block) = w.current_pane(cx)?;
    let session = w.find(&session, cx)?;
    let neighbour = session
        .window_of(&block)?
        .neighbour(&block, args.direction()?);
    neighbour
        .is_none()
        .then_some("There is no pane on that side.")
}

pub fn no_place(w: &Workspace, forward: bool, cx: &App) -> WhyNot {
    w.next_place(forward, cx)
        .is_none()
        .then_some("There is nowhere to go back or forward to.")
}

pub fn move_pane(w: &mut Workspace, toward: Option<Toward>, cx: Cx) {
    w.with_pane(cx, |w, session, block, cx| {
        if let Some(toward) = toward {
            w.move_pane(session, block, toward, cx);
        }
    });
}

pub fn swap_pane(w: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    w.with_pane(cx, |w, session, block, cx| {
        if let Some(toward) = args.direction() {
            w.swap_pane(session, block, toward, cx);
        }
    });
}

pub fn no_divider(args: &Args, w: &Workspace, cx: &App) -> WhyNot {
    let (session, block) = w.current_pane(cx)?;
    let session = w.find(&session, cx)?;
    let layer = session.window_of(&block)?.layer_of(&block)?;
    let (direction, _) = side(args.direction()?);
    let split = split_around(layer.layout.as_ref()?, &block, direction);
    // A floating window changes size itself.
    (split.is_none() && layer.is_tiled()).then_some("No divider can move that way.")
}

/// The amount is a percentage of the split.
pub fn resize(w: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    const USUAL: f64 = 5.;
    if let Some(toward) = args.direction() {
        let amount = args.number("amount").unwrap_or(USUAL);
        w.resize_pane(toward, amount as f32 / 100., cx);
    }
}

pub fn cannot_float(_: &Args, w: &Workspace, cx: &App) -> WhyNot {
    let (session, block) = w.current_pane(cx)?;
    let session = w.find(&session, cx)?;
    let tab = session.window_of(&block)?;
    let is_last = tab.tiled().is_none_or(|layer| layer.blocks.len() < 2);
    (is_last && !tab.floats(&block)).then_some("The last pane of the layout cannot float.")
}

pub fn none_floats(_: &Args, w: &Workspace, cx: &App) -> WhyNot {
    let (session, tab) = w.current_tab(cx)?;
    let session = w.find(&session, cx)?;
    let mut floats = session.window(&tab)?.floating();
    floats
        .next()
        .is_none()
        .then_some("No pane floats in this tab.")
}

pub fn rename_pane(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    w.with_pane(cx, |w, session, block, cx| {
        let pane = Named::Pane(session.clone(), block.clone());
        w.start_rename(pane, window, cx);
    });
}

pub fn move_pane_to_tab(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    if let Some(page) = PaneToTab::new(w, cx) {
        w.open_page(page, window, cx);
    }
}

pub fn go_to_directory(w: &mut Workspace, _: &Args, window: &mut Window, cx: Cx) {
    if let Some(page) = GoToFolder::new(w, window, cx) {
        w.toggle_page(page, None, window, cx);
    }
}

/// The dialog of the desktop. Its files go to the terminal as if they were dropped there.
pub fn insert_file(w: &mut Workspace, _: &Args, _: &mut Window, cx: Cx) {
    let Some(terminal) = w.terminal(cx) else {
        return;
    };
    let choose = files::choose("Insert", cx);
    cx.spawn(async move |_, cx| {
        if let Some(paths) = choose(cx).await {
            let item = files::as_item(paths);
            terminal.update(cx, |terminal, cx| terminal.drop_item(item, None, cx));
        }
    })
    .detach();
}

pub fn unknown_key(args: &Args, _: &Workspace, _: &App) -> WhyNot {
    let key = Key::parse(args.text("key")?);
    key.is_none().then_some("There is no such key.")
}

/// The program gets the key, whatever shortcut it is.
pub fn send_key(w: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    let Some(key) = args.text("key").and_then(Key::parse) else {
        return;
    };
    if let Some(pane) = w.current_pane(cx) {
        remote::press_key(w, &key, &pane, cx);
    }
}

/// Runs an action of the terminal view on the current pane.
pub fn to_terminal(w: &Workspace, action: &dyn gpui::Action, window: &mut Window, cx: Cx) {
    if let Some(terminal) = w.terminal(cx) {
        let focus = terminal.focus_handle(cx);
        focus.dispatch_action(action, window, cx);
    }
}

pub fn paste_for_script(w: &Workspace, window: &mut Window, cx: Cx) {
    if let Some(terminal) = w.terminal(cx) {
        terminal.update(cx, |terminal, cx| terminal.paste_for_script(window, cx));
    }
}

/// Calls the terminal view of the current pane.
pub fn in_terminal(
    w: &Workspace,
    cx: Cx,
    act: impl FnOnce(&mut TerminalView, &mut Context<TerminalView>),
) {
    if let Some(terminal) = w.terminal(cx) {
        terminal.update(cx, act);
    }
}

pub fn scroll_pages(w: &Workspace, pages: f64, cx: Cx) {
    in_terminal(w, cx, |terminal, cx| terminal.scroll_pages(pages, cx));
}

pub fn scroll_lines(w: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    let count = args.whole("count").unwrap_or_default();
    in_terminal(w, cx, |terminal, cx| {
        terminal.scroll_lines(count as f64, cx)
    });
}

pub fn copy_mode(name: &str, w: &Workspace, args: &Args, window: &mut Window, cx: Cx) {
    let Some(action) = copy_mode::read(name, args) else {
        return;
    };
    let count = args
        .whole("count")
        .map(|count| count.clamp(1, i64::from(u32::MAX)));
    in_terminal(w, cx, |terminal, cx| {
        if let Some(count) = count {
            terminal.set_copy_mode_count(count as u32);
        }
        terminal.copy_mode_action(action, window, cx);
    });
}

pub fn not_a_digit(args: &Args, _: &Workspace, _: &App) -> WhyNot {
    let digit = args.whole("digit")?;
    (!(0..10).contains(&digit)).then_some("A digit goes from 0 to 9.")
}

// Modes

pub fn no_such_mode(args: &Args, _: &Workspace, cx: &App) -> WhyNot {
    let mode = keymap::get(cx).keymap().mode(args.text("name")?);
    mode.is_none().then_some("There is no such mode.")
}

pub fn enter_mode(w: &mut Workspace, args: &Args, _: &mut Window, cx: Cx) {
    let once = args.yes("once").unwrap_or(false);
    if let Some(name) = args.text("name") {
        w.change_keys(cx, |keys| keys.enter(name, once));
    }
}
