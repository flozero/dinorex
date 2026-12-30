//! The list. How to add an action: see the top of `mod.rs`.

use super::args::{Kind, Param, may_have, needs};
use super::copy_mode::names as motions;
use super::do_it::*;
use super::needs::Need::{self, *};
use super::{Action, Category, Refuse, Run};
use crate::blocks::{self, NewBlock};
use crate::files;
use crate::hosts::actions as hosts;
use crate::look;
use crate::palette::{ActionList, BlockActions, GoTo, InsertPath, Scope};
use crate::quick_terminal;
use crate::settings::{Route, copy_as_lua, copy_debug_info};
use crate::sound;
use crate::tunnels;
use crate::welcome;
use crate::windows;
use crate::workspace::Workspace;
use dinorex_term_view::{self as term, TerminalView};
use dinorex_ui::{ActivityGrouping, update_settings};
use rex_client::Toward::{Down, Left, Right, Up};

const fn action(
    name: &'static str,
    title: &'static str,
    category: Category,
    keywords: &'static str,
    run: Run,
) -> Action {
    Action {
        name,
        title,
        category,
        keywords,
        run,
        ..Action::EMPTY
    }
}

impl Action {
    pub(super) const EMPTY: Self = Self {
        name: "",
        title: "",
        category: Category::App,
        keywords: "",
        params: &[],
        repeats: false,
        asks: false,
        menu_only: false,
        keys_only: false,
        opens_page: false,
        needs: &[],
        refuse: None,
        run: |_, _, _, _| {},
        setting: None,
    };

    const fn takes(mut self, params: &'static [Param]) -> Self {
        self.params = params;
        self
    }

    /// What must be there for the action to act.
    const fn needs(mut self, needs: &'static [Need]) -> Self {
        self.needs = needs;
        self
    }

    /// The same, when it depends on the arguments.
    const fn only_if(mut self, refuse: Refuse) -> Self {
        self.refuse = Some(refuse);
        self
    }

    const fn repeats(mut self) -> Self {
        self.repeats = true;
        self
    }

    const fn asks(mut self) -> Self {
        self.asks = true;
        self
    }

    const fn menu_only(mut self) -> Self {
        self.menu_only = true;
        self
    }

    const fn keys_only(mut self) -> Self {
        self.keys_only = true;
        self
    }

    const fn opens_page(mut self) -> Self {
        self.opens_page = true;
        self
    }
}

const SIDE: Param = needs("direction", Kind::OneOf(&["left", "right", "up", "down"]));
const SPLIT: Param = needs(
    "direction",
    Kind::OneOf(&["right", "down", "left", "up", "auto"]),
);
const WAY: Param = needs("direction", Kind::OneOf(&["backward", "forward"]));
const AGAIN: Param = needs("direction", Kind::OneOf(&["same", "opposite"]));
const MOTIONS: &[&str] = &motions();
const HOST: Param = may_have("host", Kind::Text);
const SESSION: Param = may_have("session_id", Kind::Text);

#[rustfmt::skip]
pub const ACTIONS: &[Action] = &[
    // Window
    action("client.window.new", "New Window", Category::Window, "create open another", |w, _, _, cx| w.new_window(cx)),
    action("client.window.close", "Close Window", Category::Window, "quit remove", |_, _, window, _| window.remove_window()),
    action("client.window.fullscreen.toggle", "Toggle Full Screen", Category::Window, "fullscreen maximize", |_, _, window, _| window.toggle_fullscreen()),
    action("client.visibility.toggle", "Toggle Visibility", Category::Window, "hide show app", |_, _, _, cx| cx.defer(windows::toggle_visibility)),
    action("client.quick_terminal.toggle", "Toggle Quick Terminal", Category::Window, "quake dropdown panel show hide", |_, _, _, cx| quick_terminal::toggle(cx)),
    action("client.close", "Close", Category::Window, "quit pane tab window", |w, _, window, cx| w.close_current_pane(window, cx)).asks(),

    // App
    action("dinorex.quit", "Quit dinorex", Category::App, "exit stop end close app", |_, _, _, cx| cx.quit()),
    action("client.palette.toggle", "Command Palette", Category::App, "commands actions", toggle_palette).keys_only(),
    action("client.notice.dismiss", "Dismiss Notice", Category::App, "hide close message alert", |w, _, _, cx| w.notices().update(cx, |notices, cx| notices.dismiss(cx))).needs(&[Notice]),
    action("client.server.restart", "Restart Server…", Category::App, "stop start daemon reboot", restart_server),
    action("dinorex.server.stop", "Stop Server…", Category::App, "end kill daemon shut down", stop_server).only_if(cannot_stop),
    action("dinorex.help", "Open the Documentation of Rex", Category::App, "help guide manual web docs", |_, _, _, cx| cx.open_url(DOCUMENTATION)),
    action("client.onboarding", "Open Onboarding Session…", Category::App, "welcome start help theme tour", welcome::open).needs(&[Server, AllTabs]).only_if(welcome::cannot_open),
    action("client.url.open", "Open URL", Category::App, "link web address", open_url).takes(&[needs("url", Kind::Text)]).only_if(no_address),
    action("client.version.copy", "Copy Version Info", Category::App, "about build number release", copy_version),

    // Settings
    action("client.settings", "Settings…", Category::Settings, "preferences options configure", open_settings).takes(&[may_have("page", Kind::Text)]).only_if(no_such_page),
    action("client.diagnostics", "Rex Diagnostics…", Category::Settings, "server status logs gpu network api figures problems", |w, _, window, cx| w.open_settings(Route::named("diagnostics"), window, cx)),
    action("client.agents.setup", "Set Up Rex for Agents…", Category::Settings, "claude codex opencode pi antigravity skill hook install remove integrations", |w, _, window, cx| w.open_settings(Route::named("integrations"), window, cx)),
    action("client.debug.copy", "Copy Debug Info", Category::Settings, "report bug versions clipboard", |_, _, window, cx| copy_debug_info(window, cx)),
    action("client.theme.change", "Change Theme…", Category::Settings, "colors palette choose", change_theme).takes(&[may_have("name", Kind::Text)]).only_if(no_such_theme).opens_page(),
    action("dinorex.ghostty.import", "Bring Over Ghostty Settings…", Category::Settings, "import migrate theme font terminal", bring_ghostty).only_if(|_, _, _| no_ghostty()).asks(),
    action("client.theme.import", "Import Theme", Category::Settings, "ghostty iterm file colors", import_theme).takes(&[needs("path", Kind::Text)]),
    action("dinorex.settings.copy_link", "Copy Link", Category::Settings, "", copy_settings_link).takes(&[needs("page", Kind::Text)]).only_if(no_such_page).menu_only(),
    action("dinorex.theme.edit", "Edit Theme…", Category::Settings, "", |w, args, window, cx| with_theme(w, args, cx, |screen, theme, cx| screen.edit_theme(theme, window, cx))).takes(&[needs("name", Kind::Text)]).only_if(no_such_theme).menu_only(),
    action("dinorex.theme.copy", "Edit a Copy…", Category::Settings, "", |w, args, window, cx| with_theme(w, args, cx, |screen, theme, cx| screen.edit_copy(&theme, window, cx))).takes(&[needs("name", Kind::Text)]).only_if(no_such_theme).menu_only(),
    action("dinorex.theme.remove", "Remove Theme…", Category::Settings, "", |w, args, window, cx| with_theme(w, args, cx, |screen, theme, cx| screen.ask_to_remove(theme, window, cx))).takes(&[needs("name", Kind::Text)]).only_if(no_such_theme).menu_only(),
    action("client.appearance.switch_mode", "Switch between Light and Dark", Category::Settings, "appearance night day scheme", switch_mode).takes(&[may_have("mode", Kind::OneOf(&["light", "dark", "toggle"]))]),

    // Session
    action("session.new", "New Session", Category::Session, "create add", hosts::new_session_near).needs(&[AllTabs]).only_if(hosts::cannot_make_one),
    action("session.switch", "Change Session…", Category::Session, "go switch jump list choose", |w, _, window, cx| w.toggle_sessions(window, cx)).needs(&[AllTabs]).opens_page(),
    action("session.select", "Go to Session", Category::Session, "show jump id", select_session).takes(&[needs("session_id", Kind::Text), may_have("window_id", Kind::Text)]).needs(&[AllTabs]).only_if(no_such_session),
    action("session.next", "Next Session", Category::Session, "cycle forward down", |w, _, _, cx| w.step_session(true, cx)).needs(&[AllTabs, Sessions]).repeats(),
    action("session.previous", "Previous Session", Category::Session, "cycle back up", |w, _, _, cx| w.step_session(false, cx)).needs(&[AllTabs, Sessions]).repeats(),
    action("session.rename", "Rename Session", Category::Session, "name title label", rename_session).needs(&[Server, AllTabs, Session]).opens_page(),
    action("dinorex.session.copy_link", "Copy Session Link", Category::Session, "rex url address clipboard share", copy_session_link).needs(&[Session]),
    action("session.close", "Close Session", Category::Session, "delete remove end kill", |w, _, window, cx| w.close_current_session(window, cx)).needs(&[Server, AllTabs, Session]).asks(),
    action("session.undo_close", "Undo Close", Category::Session, "reopen restore back last tab pane session", |w, _, _, cx| w.undo_close(cx)).needs(&[Server]),
    action("session.refresh", "Refresh Sessions", Category::Session, "reload read again sync", |w, _, _, cx| w.core().read(cx).rex().refresh()),
    action("session.collapse", "Collapse Session", Category::Session, "fold hide sidebar", |w, args, _, cx| collapse(w, args, true, cx)).takes(&[SESSION]).needs(&[AllTabs, Session, Sidebar]).only_if(no_such_session),
    action("session.expand", "Expand Session", Category::Session, "unfold open sidebar", |w, args, _, cx| collapse(w, args, false, cx)).takes(&[SESSION]).needs(&[AllTabs, Session, Sidebar]).only_if(no_such_session),
    action("session.collapse_others", "Collapse Other Sessions", Category::Session, "fold hide sidebar", |w, args, _, cx| collapse_others(w, args, true, cx)).takes(&[SESSION]).needs(&[AllTabs, Sessions, Sidebar]).only_if(no_such_session),
    action("dinorex.session.expand_all", "Expand All Sessions", Category::Session, "unfold open sidebar", |w, args, _, cx| collapse_others(w, args, false, cx)).needs(&[AllTabs, Sessions, Sidebar]),
    action("dinorex.session.move_up", "Move Session Up", Category::Session, "order before", |w, _, _, cx| w.shift_session(false, cx)).needs(&[Server, AllTabs, Session]).only_if(|_, w, cx| no_room_for_session(w, false, cx)).repeats(),
    action("dinorex.session.move_down", "Move Session Down", Category::Session, "order after", |w, _, _, cx| w.shift_session(true, cx)).needs(&[Server, AllTabs, Session]).only_if(|_, w, cx| no_room_for_session(w, true, cx)).repeats(),

    // Hosts
    action("session.new.on_host", "New Session on Host…", Category::Session, "create remote server computer", hosts::new_session).takes(&[HOST]).needs(&[AllTabs]).only_if(hosts::cannot_make_session).opens_page(),
    action("client.host.switch", "Switch Host…", Category::App, "go remote server computer", hosts::switch).takes(&[HOST]).needs(&[AllTabs]).only_if(hosts::cannot_switch).opens_page(),
    action("client.host.add", "Add Remote Host…", Category::App, "ssh server computer connect new", hosts::add).opens_page(),
    action("client.host.connect", "Connect Host…", Category::App, "ssh server remote computer", hosts::connect).takes(&[HOST]).only_if(hosts::cannot_connect).opens_page(),
    action("client.host.disconnect", "Disconnect Host…", Category::App, "ssh server remote computer close", hosts::disconnect).takes(&[HOST]).only_if(hosts::cannot_disconnect).opens_page(),
    action("client.host.remove", "Remove Host…", Category::App, "delete forget server remote computer", hosts::remove).takes(&[HOST]).only_if(hosts::cannot_remove).opens_page(),
    action("dinorex.host.edit", "Edit Hosts…", Category::App, "remote server address name color", hosts::edit).takes(&[HOST]),
    action("client.pair_device", "Pair Device with QR Code…", Category::App, "phone camera link remote", hosts::pair_device).only_if(hosts::cannot_pair),
    action("dinorex.host.show", "Show Host Details", Category::App, "", hosts::show).menu_only(),
    action("dinorex.host.retry", "Try Host Again", Category::App, "", hosts::retry).menu_only(),
    action("dinorex.host.move_up", "Move Host Up", Category::App, "", hosts::move_up).menu_only(),
    action("dinorex.host.move_down", "Move Host Down", Category::App, "", hosts::move_down).menu_only(),

    // Tab
    action("client.tab.new", "New Tab", Category::Tab, "create add open", new_tab).needs(&[Server, AllTabs]),
    action("dinorex.tab.copy_link", "Copy Tab Link", Category::Tab, "rex url address clipboard share", copy_tab_link).needs(&[Tab]),
    action("client.tab.close", "Close Tab", Category::Tab, "remove end", |w, _, window, cx| w.close_current_tabs(window, cx)).needs(&[Server, Tab]).asks(),
    action("client.tab.close_others", "Close Other Tabs", Category::Tab, "keep only this", |w, _, window, cx| w.close_other_tabs(window, cx)).needs(&[Server, AllTabs, Tab, Tabs]).asks(),
    action("client.tab.rename", "Rename Tab", Category::Tab, "name title label", rename_tab).needs(&[Server, AllTabs, Tab]).opens_page(),
    action("client.tab.next", "Show Next Tab", Category::Tab, "cycle forward right", |w, _, _, cx| w.step_tab(true, cx)).needs(&[AllTabs, Tab]).repeats(),
    action("client.tab.previous", "Show Previous Tab", Category::Tab, "cycle back left", |w, _, _, cx| w.step_tab(false, cx)).needs(&[AllTabs, Tab]).repeats(),
    action("client.tab.goto", "Go to Tab", Category::Tab, "select number jump", go_to_tab).takes(&[needs("index", Kind::Whole)]).needs(&[AllTabs]).only_if(no_such_tab),
    action("client.tab.move", "Move Tab", Category::Tab, "order place", |w, args, _, cx| w.shift_tabs(is_forward(args), cx)).takes(&[WAY]).needs(&[Server, AllTabs, Tab, Tabs]).repeats(),
    action("client.tab.move.backward", "Move Tab Backward", Category::Tab, "order left up before", |w, _, _, cx| w.shift_tabs(false, cx)).needs(&[Server, AllTabs, Tab, Tabs]).repeats(),
    action("client.tab.move.forward", "Move Tab Forward", Category::Tab, "order right down after", |w, _, _, cx| w.shift_tabs(true, cx)).needs(&[Server, AllTabs, Tab, Tabs]).repeats(),
    action("client.tab.move_to_new_window", "Move Tab to New Window", Category::Tab, "detach tear off separate", |w, _, _, cx| w.tabs_to_new_window(cx)).needs(&[AllTabs, Tab]),
    action("client.tab.move_to_previous_session", "Move Tab to Previous Session", Category::Tab, "send above", |w, _, _, cx| w.send_tabs(false, cx)).needs(&[Server, AllTabs, Tab, Sessions]),
    action("client.tab.move_to_next_session", "Move Tab to Next Session", Category::Tab, "send below", |w, _, _, cx| w.send_tabs(true, cx)).needs(&[Server, AllTabs, Tab, Sessions]),
    action("client.tab.mute", "Mute Tab", Category::Tab, "unmute silent notifications sounds quiet", mute_tab).takes(&[may_have("muted", Kind::Yes), may_have("window_id", Kind::Text)]).needs(&[Tab]).only_if(no_such_place),
    action("client.tab.unread", "Mark as Unread", Category::Tab, "read activity later remind attention", mark_unread).takes(&[may_have("unread", Kind::Yes), may_have("block_id", Kind::Text), may_have("window_id", Kind::Text)]).needs(&[Tab]).only_if(no_such_place),
    action("dinorex.tab.read", "Mark as Read", Category::Tab, "seen activity done attention", |w, _, _, cx| w.mark_unread(&w.panes_to_mark(cx), false, cx)).needs(&[Tab]).only_if(|_, w, cx| nothing_unread(w, cx)),
    action("dinorex.tab.move_to_session", "Move Tab to Session…", Category::Tab, "send other", move_tab_to_session).needs(&[Server, AllTabs, Tab, Sessions]).opens_page(),
    action("dinorex.tab.merge", "Move into Current Tab", Category::Tab, "join panes", |w, _, _, cx| w.merge_tabs(cx)).needs(&[Server, AllTabs]).only_if(nothing_to_merge),
    action("dinorex.tab.go_to_window", "Go to Window", Category::Tab, "show find", |w, _, _, cx| w.go_to_window(cx)).needs(&[AllTabs, Tab]).only_if(not_elsewhere),
    action("dinorex.tab.restore", "Restore Tab", Category::Tab, "back this window", |w, _, _, cx| w.restore_tab(cx)).needs(&[AllTabs, Tab]).only_if(not_elsewhere),

    // Pane
    action("pane.split", "Split Pane", Category::Pane, "divide new terminal", |w, args, _, cx| split(w, args.direction(), cx)).takes(&[SPLIT]).needs(&[Server, Pane]),
    action("pane.split.right", "Split Pane Right", Category::Pane, "divide new terminal beside", |w, _, _, cx| split(w, Some(Right), cx)).needs(&[Server, Pane]),
    action("pane.split.down", "Split Pane Down", Category::Pane, "divide new terminal below", |w, _, _, cx| split(w, Some(Down), cx)).needs(&[Server, Pane]),
    action("pane.split.left", "Split Pane Left", Category::Pane, "divide new terminal beside", |w, _, _, cx| split(w, Some(Left), cx)).needs(&[Server, Pane]),
    action("pane.split.up", "Split Pane Up", Category::Pane, "divide new terminal above", |w, _, _, cx| split(w, Some(Up), cx)).needs(&[Server, Pane]),
    action("pane.split.auto", "Split Pane Best Fit", Category::Pane, "divide new terminal automatic", |w, _, _, cx| split(w, None, cx)).needs(&[Server, Pane]),
    action("dinorex.block.new", "New Block…", Category::Pane, "file browser files viewer plugin create add open type", |w, _, window, cx| w.toggle_page(NewBlock, None, window, cx)).needs(&[Server, AllTabs]).opens_page(),
    action("dinorex.pane.new.on_host", "New Pane on Host…", Category::Pane, "remote server computer split shell", blocks::on_host::open).takes(&[HOST]).needs(&[Server]).only_if(blocks::on_host::why_not).opens_page(),
    action("dinorex.block.open", "Open Block", Category::Pane, "file browser files viewer plugin create add type", blocks::open).takes(&[needs("type", Kind::Text), may_have("where", Kind::OneOf(blocks::Place::NAMES)), may_have("options", Kind::Table)]).needs(&[Server]).only_if(blocks::cannot_open).keys_only(),
    action("dinorex.block.actions", "Block Actions…", Category::Pane, "file browser viewer plugin", |w, _, window, cx| w.open_page(BlockActions, window, cx)).needs(&[Server, Pane]).only_if(blocks::no_actions).opens_page(),
    action("pane.focus", "Focus Pane", Category::Pane, "go select", |w, args, _, cx| focus(w, args, cx)).takes(&[SIDE, may_have("wrap", Kind::Yes)]).needs(&[Panes]).only_if(no_way_to_go).repeats(),
    action("pane.focus.left", "Focus Pane Left", Category::Pane, "go select", |w, _, _, cx| w.focus_toward(Left, true, cx)).needs(&[Panes]).repeats(),
    action("pane.focus.right", "Focus Pane Right", Category::Pane, "go select", |w, _, _, cx| w.focus_toward(Right, true, cx)).needs(&[Panes]).repeats(),
    action("pane.focus.up", "Focus Pane Up", Category::Pane, "go select above", |w, _, _, cx| w.focus_toward(Up, true, cx)).needs(&[Panes]).repeats(),
    action("pane.focus.down", "Focus Pane Down", Category::Pane, "go select below", |w, _, _, cx| w.focus_toward(Down, true, cx)).needs(&[Panes]).repeats(),
    action("pane.focus_next", "Focus Next Pane", Category::Pane, "cycle forward", |w, _, _, cx| w.step_pane(true, cx)).needs(&[Panes]).repeats(),
    action("pane.focus_previous", "Focus Previous Pane", Category::Pane, "cycle back", |w, _, _, cx| w.step_pane(false, cx)).needs(&[Panes]).repeats(),
    action("client.toolbar.reveal", "Reveal Toolbar", Category::View, "show peek tab bar hidden", |w, _, _, cx| w.reveal_toolbar(cx)).only_if(no_hidden_toolbar),
    action("client.pane_header.reveal", "Reveal Pane Header", Category::View, "show peek title hidden", |w, _, _, cx| w.reveal_pane_header(cx)).only_if(no_hidden_header),
    action("client.navigate.back", "Navigate Back", Category::Pane, "history before return", |w, _, window, cx| w.navigate(false, window, cx)).only_if(|_, w, cx| no_place(w, false, cx)).repeats(),
    action("client.navigate.forward", "Navigate Forward", Category::Pane, "history after", |w, _, window, cx| w.navigate(true, window, cx)).only_if(|_, w, cx| no_place(w, true, cx)).repeats(),
    action("pane.move", "Move Pane", Category::Pane, "place swap order", |w, args, _, cx| move_pane(w, args.direction(), cx)).takes(&[SIDE]).needs(&[Server, Panes]).repeats(),
    action("pane.move.left", "Move Pane Left", Category::Pane, "place swap order", |w, _, _, cx| move_pane(w, Some(Left), cx)).needs(&[Server, Panes]).repeats(),
    action("pane.move.right", "Move Pane Right", Category::Pane, "place swap order", |w, _, _, cx| move_pane(w, Some(Right), cx)).needs(&[Server, Panes]).repeats(),
    action("pane.move.up", "Move Pane Up", Category::Pane, "place swap order above", |w, _, _, cx| move_pane(w, Some(Up), cx)).needs(&[Server, Panes]).repeats(),
    action("pane.move.down", "Move Pane Down", Category::Pane, "place swap order below", |w, _, _, cx| move_pane(w, Some(Down), cx)).needs(&[Server, Panes]).repeats(),
    action("dinorex.pane.swap", "Swap Pane", Category::Pane, "exchange neighbour", swap_pane).takes(&[SIDE]).needs(&[Server, Panes]).only_if(no_neighbour),
    action("pane.move_to_new_tab", "Move Pane to New Tab", Category::Pane, "detach separate", |w, _, _, cx| w.with_pane(cx, Workspace::pane_to_new_tab)).needs(&[Server, AllTabs, Panes]),
    action("pane.move_to_tab", "Move Pane to Tab…", Category::Pane, "send join other", move_pane_to_tab).needs(&[Server, AllTabs, Pane]).opens_page(),
    action("pane.go_to", "Go to Anything…", Category::Pane, "switch jump session tab pane agent", |w, _, window, cx| w.toggle_page(GoTo::new(Scope::Blocks), None, window, cx)).needs(&[AllTabs]).opens_page(),
    action("pane.view_activity", "View Activity…", Category::Pane, "agents status blocked waiting done list", |w, _, window, cx| w.show_activity(window, cx)).needs(&[AllTabs, Activity]),
    action("pane.go_to_directory", "Go to Directory…", Category::Pane, "cd folder new tab open path", go_to_directory).needs(&[Server, Pane]).opens_page(),
    action("pane.insert_path", "Insert Path…", Category::Pane, "file folder name write", InsertPath::open).needs(&[Server, Terminal]).opens_page(),
    action("pane.insert_file", "Insert File…", Category::Pane, "path choose attach upload", insert_file).needs(&[Terminal]),
    action("client.quick_look", "Quick Look", Category::Pane, "preview show file image link", look::toggle).needs(&[Terminal]).asks(),
    action("client.host.forward_port", "Forward Port…", Category::App, "tunnel localhost open web browser ssh", tunnels::forward).needs(&[Server, Pane]).only_if(tunnels::same_computer).opens_page(),
    action("dinorex.port.share", "Share Port with Server…", Category::App, "tunnel reverse localhost listen ssh", tunnels::share).needs(&[Server, Pane]).only_if(tunnels::same_computer).opens_page(),
    action("client.host.close_port_forward", "Close Port Forward…", Category::App, "tunnel stop", tunnels::close).only_if(tunnels::none_open).opens_page(),
    action("dinorex.microphone.open", "Open Microphone…", Category::App, "sound audio record voice", sound::ask_microphone).needs(&[Server, Session]).only_if(sound::no_microphone),
    action("dinorex.microphone.close", "Close Microphone", Category::App, "sound audio mute stop", sound::close_microphone).only_if(sound::microphone_closed),
    action("dinorex.speaker.open", "Open Speaker", Category::App, "sound audio play listen", sound::open_speaker).needs(&[Server, Session]).only_if(sound::no_speaker),
    action("dinorex.speaker.close", "Close Speaker", Category::App, "sound audio mute stop", sound::close_speaker).only_if(sound::speaker_closed),
    action("dinorex.file.open", "Open File…", Category::Pane, "folder viewer browser path show", files::open).needs(&[Server, Pane]).opens_page(),
    action("dinorex.file.download", "Download File…", Category::Pane, "copy save folder", files::download).needs(&[Server, Pane]).only_if(files::same_computer).opens_page(),
    action("dinorex.file.upload", "Upload Files…", Category::Pane, "copy send folder", files::upload).needs(&[Server, Pane]).only_if(files::same_computer),
    action("dinorex.transfers.show", "Transfers…", Category::Pane, "copy upload download progress cancel stop", |w, _, window, cx| files::show_transfers(w, window, cx)).only_if(files::nothing_moves).opens_page(),
    action("pane.resize", "Resize Pane", Category::Pane, "divider larger smaller wider taller", resize).takes(&[SIDE, may_have("amount", Kind::Size)]).needs(&[Server, Panes, NoZoom]).only_if(no_divider).repeats(),
    action("pane.balance", "Balance Splits", Category::Pane, "even equal size", |w, _, _, cx| w.balance(cx)).needs(&[Server, Panes, NoZoom]),
    action("pane.zoom", "Zoom Pane", Category::Pane, "maximize fill restore", |w, _, _, cx| w.with_pane(cx, Workspace::toggle_zoom)).needs(&[Server, Panes]),
    action("pane.float", "Float or Dock Pane", Category::Pane, "floating window over tiled detach", |w, _, _, cx| w.with_pane(cx, Workspace::toggle_float)).needs(&[Server, Pane]).only_if(cannot_float),
    action("pane.new_floating", "New Floating Pane", Category::Pane, "window over terminal create", |w, _, _, cx| w.new_floating(cx)).needs(&[Server, Tab]),
    action("pane.minimize_floating", "Minimize Floating Window", Category::Pane, "hide restore capsule", |w, _, _, cx| w.toggle_minimized(cx)).needs(&[Server, Pane]).only_if(none_floats),
    action("pane.minimize_all_floating", "Minimize All Floating Windows", Category::Pane, "hide show restore capsules", |w, _, _, cx| w.toggle_all_minimized(cx)).needs(&[Server, Tab]).only_if(none_floats),
    action("pane.rename", "Rename Pane", Category::Pane, "name title label", rename_pane).needs(&[Server, Pane]).opens_page(),
    action("pane.copy_id", "Copy Block ID", Category::Pane, "identifier clipboard", |w, _, _, cx| w.with_pane(cx, |w, _, block, cx| w.copy_pane_id(block, cx))).needs(&[Pane]),
    action("pane.close", "Close Pane", Category::Pane, "remove end", |w, _, window, cx| w.close_current_pane(window, cx)).needs(&[Server, Pane]).asks(),
    action("pane.close_others", "Close Other Panes", Category::Pane, "keep only this", |w, _, window, cx| w.close_other_panes(window, cx)).needs(&[Server, Panes]).asks(),
    action("pane.copy", "Copy from Pane", Category::Pane, "selection clipboard text", |w, _, window, cx| to_terminal(w, &term::Copy, window, cx)).needs(&[Terminal]),
    action("pane.paste", "Paste into Pane", Category::Pane, "clipboard insert text", |w, _, window, cx| to_terminal(w, &term::Paste, window, cx)).needs(&[Terminal]).repeats(),
    // A terminal has nothing to cut. The key must not reach the program.
    action("dinorex.cut", "Cut", Category::Pane, "", |_, _, _, _| {}).needs(&[Terminal]).menu_only(),
    action("pane.select_all", "Select All in Pane", Category::Pane, "selection text everything", |w, _, window, cx| to_terminal(w, &term::SelectAll, window, cx)).needs(&[Terminal]),
    action("pane.send_key", "Send Key", Category::Pane, "press type", send_key).takes(&[needs("key", Kind::Text)]).needs(&[Server, Pane]).only_if(unknown_key).repeats(),
    action("client.scroll.page_up", "Scroll Page Up", Category::Pane, "history before", |w, _, _, cx| scroll_pages(w, -1., cx)).needs(&[Terminal]).repeats(),
    action("client.scroll.page_down", "Scroll Page Down", Category::Pane, "history after", |w, _, _, cx| scroll_pages(w, 1., cx)).needs(&[Terminal]).repeats(),
    action("client.scroll.lines", "Scroll by Lines", Category::Pane, "history rows up down", scroll_lines).takes(&[needs("count", Kind::Whole)]).needs(&[Terminal]).repeats(),
    action("client.scroll.pages", "Scroll by Pages", Category::Pane, "history half up down", |w, args, _, cx| scroll_pages(w, args.number("count").unwrap_or_default(), cx)).takes(&[needs("count", Kind::Number)]).needs(&[Terminal]).repeats(),
    action("client.scroll.top", "Scroll to Top", Category::Pane, "history start first oldest", |w, _, window, cx| to_terminal(w, &term::ScrollToTop, window, cx)).needs(&[Terminal]),
    action("client.scroll.bottom", "Scroll to Bottom", Category::Pane, "history end last newest", |w, _, window, cx| to_terminal(w, &term::ScrollToBottom, window, cx)).needs(&[Terminal]),
    // About the link of the menu over the text.
    action("dinorex.link.open", "Open Link", Category::Pane, "", |w, _, window, cx| to_terminal(w, &term::OpenLink, window, cx)).needs(&[Terminal]).menu_only(),
    action("dinorex.link.look", "Quick Look", Category::Pane, "", |w, _, window, cx| to_terminal(w, &term::PreviewLink, window, cx)).needs(&[Terminal]).menu_only(),
    action("dinorex.link.open_in_pane", "Open in Pane", Category::Pane, "", |w, _, _, cx| files::link_in_pane(w, cx)).needs(&[Terminal]).menu_only(),
    action("dinorex.link.download", "Download", Category::Pane, "", |w, _, _, cx| files::download_link(w, cx)).needs(&[Terminal]).only_if(files::same_computer).menu_only(),
    action("dinorex.link.copy", "Copy Link", Category::Pane, "", |w, _, window, cx| to_terminal(w, &term::CopyLink, window, cx)).needs(&[Terminal]).menu_only(),
    action("dinorex.link.reveal", "Show in File Manager", Category::Pane, "", |w, _, window, cx| to_terminal(w, &term::RevealLink, window, cx)).needs(&[Terminal]).menu_only(),

    // Find and copy mode
    action("client.find.open", "Find…", Category::Pane, "search text scrollback look for", |w, _, window, cx| in_terminal(w, cx, |terminal, cx| terminal.find(window, cx))).needs(&[Terminal]),
    action("client.find.next", "Find Next", Category::Pane, "search match again up", |w, _, window, cx| in_terminal(w, cx, |terminal, cx| terminal.find_next(window, cx))).needs(&[Terminal]).repeats(),
    action("client.find.previous", "Find Previous", Category::Pane, "search match back down", |w, _, window, cx| in_terminal(w, cx, |terminal, cx| terminal.find_previous(window, cx))).needs(&[Terminal, Finding]).repeats(),
    action("client.prompt.previous", "Jump to Previous Prompt", Category::Pane, "scroll command shell up", |w, _, _, cx| in_terminal(w, cx, TerminalView::previous_prompt)).needs(&[Terminal]).repeats(),
    action("client.prompt.next", "Jump to Next Prompt", Category::Pane, "scroll command shell down", |w, _, _, cx| in_terminal(w, cx, TerminalView::next_prompt)).needs(&[Terminal]).repeats(),
    action("pane.copy_mode.enter", "Enter Copy Mode", Category::Pane, "keyboard select text vim cursor", |w, _, _, cx| in_terminal(w, cx, TerminalView::enter_copy_mode)).needs(&[Terminal]),
    action("pane.copy_mode.exit", "Exit Copy Mode", Category::Pane, "leave stop", |w, args, window, cx| copy_mode("pane.copy_mode.exit", w, args, window, cx)).needs(&[CopyMode]),
    action("pane.copy_mode.move", "Move Copy Mode Cursor", Category::Pane, "word line page scroll", |w, args, window, cx| copy_mode("pane.copy_mode.move", w, args, window, cx)).takes(&[needs("to", Kind::OneOf(MOTIONS)), may_have("count", Kind::Whole), may_have("select", Kind::Yes)]).needs(&[CopyMode]).repeats(),
    action("pane.copy_mode.select", "Select in Copy Mode", Category::Pane, "visual character line rectangle", |w, args, window, cx| copy_mode("pane.copy_mode.select", w, args, window, cx)).takes(&[needs("mode", Kind::OneOf(&["char", "line", "block"]))]).needs(&[CopyMode]),
    action("pane.copy_mode.swap_ends", "Swap Copy Mode Selection Ends", Category::Pane, "other side start", |w, args, window, cx| copy_mode("pane.copy_mode.swap_ends", w, args, window, cx)).needs(&[CopyMode]),
    action("pane.copy_mode.yank", "Yank Copy Mode Selection", Category::Pane, "clipboard", |w, args, window, cx| copy_mode("pane.copy_mode.yank", w, args, window, cx)).needs(&[CopyMode]),
    action("pane.copy_mode.copy_to_line_end", "Yank to End of Line in Copy Mode", Category::Pane, "clipboard rest", |w, args, window, cx| copy_mode("pane.copy_mode.copy_to_line_end", w, args, window, cx)).needs(&[CopyMode]),
    action("pane.copy_mode.search", "Search in Copy Mode", Category::Pane, "find text", |w, args, window, cx| copy_mode("pane.copy_mode.search", w, args, window, cx)).takes(&[WAY]).needs(&[CopyMode]),
    action("pane.copy_mode.search_again", "Repeat Copy Mode Search", Category::Pane, "find next match", |w, args, window, cx| copy_mode("pane.copy_mode.search_again", w, args, window, cx)).takes(&[AGAIN]).needs(&[CopyMode]).repeats(),
    action("pane.copy_mode.find", "Find Character in Copy Mode", Category::Pane, "line jump", |w, args, window, cx| copy_mode("pane.copy_mode.find", w, args, window, cx)).takes(&[WAY, may_have("till", Kind::Yes)]).needs(&[CopyMode]),
    action("pane.copy_mode.find_again", "Repeat Copy Mode Character Find", Category::Pane, "line jump", |w, args, window, cx| copy_mode("pane.copy_mode.find_again", w, args, window, cx)).takes(&[AGAIN]).needs(&[CopyMode]).repeats(),
    action("pane.copy_mode.count", "Type Copy Mode Count", Category::Pane, "number repeat digit", |w, args, window, cx| copy_mode("pane.copy_mode.count", w, args, window, cx)).takes(&[needs("digit", Kind::Whole)]).needs(&[CopyMode]).only_if(not_a_digit),

    // Keys
    action("client.shortcuts.edit", "Change Shortcut…", Category::Keys, "keyboard bind keys key customize record", |w, _, window, cx| w.toggle_page(ActionList, None, window, cx)).opens_page(),
    action("client.list.next", "Select Next Item", Category::Keys, "list down", |w, _, _, cx| w.step_list(true, cx)).needs(&[List]).repeats().keys_only(),
    action("client.list.previous", "Select Previous Item", Category::Keys, "list up", |w, _, _, cx| w.step_list(false, cx)).needs(&[List]).repeats().keys_only(),
    action("client.key_hints.show", "Show Key Hints", Category::Keys, "which key sequence prefix cheat sheet", |w, _, _, cx| w.show_hints(cx)).needs(&[Hints]).keys_only(),
    action("client.shortcuts.copy_lua", "Copy Shortcuts as Lua", Category::Keys, "init.lua export bind config clipboard", |_, _, _, cx| copy_as_lua(cx)),
    action("client.mode.enter", "Enter Mode", Category::Keys, "shortcuts table modal", enter_mode).takes(&[needs("name", Kind::Text), may_have("once", Kind::Yes)]).only_if(no_such_mode),
    action("client.mode.exit", "Exit Mode", Category::Keys, "shortcuts leave", |w, _, _, cx| w.change_keys(cx, |keys| keys.exit())).needs(&[Mode]),
    action("client.mode.exit_all", "Exit All Modes", Category::Keys, "shortcuts leave", |w, _, _, cx| w.change_keys(cx, |keys| keys.exit_all())).needs(&[Mode]),

    // View
    action("client.font.increase", "Increase Font Size", Category::View, "text larger bigger zoom", |w, _, window, cx| to_terminal(w, &term::IncreaseFontSize, window, cx)).needs(&[Terminal]).repeats(),
    action("client.font.decrease", "Decrease Font Size", Category::View, "text smaller zoom", |w, _, window, cx| to_terminal(w, &term::DecreaseFontSize, window, cx)).needs(&[Terminal]).repeats(),
    action("client.font.reset", "Reset Font Size", Category::View, "text normal default zoom", |w, _, window, cx| to_terminal(w, &term::ResetFontSize, window, cx)).needs(&[Terminal]),
    action("dinorex.font.increase_all", "Increase Font Size in All Panes", Category::View, "text larger bigger zoom", |w, _, window, cx| to_terminal(w, &term::IncreaseAllFontSizes, window, cx)).needs(&[Terminal]).repeats(),
    action("dinorex.font.decrease_all", "Decrease Font Size in All Panes", Category::View, "text smaller zoom", |w, _, window, cx| to_terminal(w, &term::DecreaseAllFontSizes, window, cx)).needs(&[Terminal]).repeats(),
    action("dinorex.font.reset_all", "Reset Font Size in All Panes", Category::View, "text normal default zoom", |w, _, window, cx| to_terminal(w, &term::ResetAllFontSizes, window, cx)).needs(&[Terminal]),
    action("client.sidebar.toggle", "Toggle Sidebar", Category::View, "fold open hide show", |w, _, _, cx| w.toggle_sidebar(cx)).needs(&[AllTabs]),
    action("client.sidebar.activity.toggle", "Toggle Activity", Category::View, "agents status blocked waiting done notifications", |w, _, window, cx| w.toggle_activity(window, cx)).needs(&[AllTabs, Activity]),
    action("client.sidebar.activity.by_priority", "Group Activity by Priority", Category::View, "sort status agents", |w, _, _, cx| w.group_activity(ActivityGrouping::Priority, cx)).needs(&[Activity]),
    action("client.sidebar.activity.by_session", "Group Activity by Session", Category::View, "sort agents", |w, _, _, cx| w.group_activity(ActivityGrouping::Session, cx)).needs(&[Activity]),
    action("dinorex.activity.idle", "Show or Hide Idle Processes", Category::View, "activity agents", |_, _, _, cx| update_settings(cx, |settings| settings.idle_in_activity = !settings.idle_in_activity)).needs(&[Activity]),
    action("dinorex.activity.clear", "Clear Activity", Category::View, "done failed read dismiss all", |w, _, _, cx| w.clear_activity(cx)).needs(&[Activity]),
    action("dinorex.activity.next", "Go to Next Waiting Pane", Category::Pane, "activity attention blocked done agent unread", |w, _, _, cx| w.step_waiting(true, cx)).needs(&[AllTabs]).only_if(|_, w, cx| nothing_waits(w, cx)),
    action("dinorex.activity.previous", "Go to Previous Waiting Pane", Category::Pane, "activity attention blocked done agent unread", |w, _, _, cx| w.step_waiting(false, cx)).needs(&[AllTabs]).only_if(|_, w, cx| nothing_waits(w, cx)),
    action("dinorex.sidebar.one_host.toggle", "Show or Hide Other Hosts", Category::View, "filter sidebar remote only server", hosts::filter).needs(&[AllTabs]).only_if(hosts::cannot_filter),
    action("dinorex.sidebar.hosts.all", "Show All Hosts", Category::View, "filter sidebar remote server", hosts::show_all).needs(&[AllTabs]).only_if(hosts::cannot_filter),
    action("dinorex.sidebar.hosts.online", "Show Only Online Hosts", Category::View, "filter sidebar remote connected server", hosts::show_online).needs(&[AllTabs]).only_if(hosts::cannot_filter),
    action("dinorex.sidebar.hosts.choose", "Choose Hosts in Sidebar…", Category::View, "filter show hide remote server", hosts::show_one).takes(&[HOST]).needs(&[AllTabs]).only_if(hosts::cannot_filter),
    action("client.sidebar.filter.focus", "Focus Tab Filter", Category::View, "search find sidebar", |w, _, window, cx| w.focus_filter(window, cx)).needs(&[AllTabs]),
    action("client.tab_style.toggle", "Toggle Toolbar Layout", Category::View, "tabs bar sidebar above left", |w, _, _, cx| w.toggle_placement(cx)).needs(&[AllTabs]),
    action("client.config.copy_path", "Copy Config File Path", Category::View, "init.lua where file clipboard", copy_config_path).only_if(|_, _, cx| no_config(cx)),
    action("client.config.reload", "Reload Config", Category::View, "init.lua read again shortcuts", reload_config).needs(&[Server]),
];
