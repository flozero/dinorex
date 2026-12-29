//! What an action needs to act, and what people read when it is not there.

use crate::workspace::Workspace;
use dinorex_ui::Settings;
use gpui::App;

pub const HIDDEN: &str = "The pane is not on screen.";

#[derive(Clone, Copy, Debug)]
pub enum Need {
    Server,
    /// A window that shows every tab, not one made for a single tab.
    AllTabs,
    Session,
    Sessions,
    Tab,
    Tabs,
    Pane,
    Panes,
    /// Panes side by side on screen: a zoomed one hides the others.
    NoZoom,
    /// A terminal on screen.
    Terminal,
    CopyMode,
    Finding,
    Sidebar,
    /// The settings let programs show their status.
    Activity,
    Notice,
    Mode,
    /// A sequence that waits for a key, or a mode.
    Hints,
    /// The palette, or another list with a field.
    List,
}

impl Need {
    /// Whether it is about the pane, the tab or the session that is current.
    pub fn is_place(self) -> bool {
        match self {
            Self::Session | Self::Tab | Self::Tabs | Self::Pane | Self::Panes => true,
            Self::NoZoom | Self::Terminal | Self::CopyMode | Self::Finding => true,
            Self::Server | Self::AllTabs | Self::Sessions | Self::Sidebar | Self::Notice => false,
            Self::Activity => false,
            Self::Mode | Self::Hints | Self::List => false,
        }
    }

    /// Why the action cannot act. `None`: what it needs is there.
    pub fn missing(self, workspace: &Workspace, cx: &App) -> Option<&'static str> {
        let state = workspace.core().read(cx).state();
        let session = || state.session(&workspace.current_session()?).cloned();
        let panes = || {
            let (session, pane) = workspace.current_pane(cx)?;
            let session = state.session(&session)?;
            session.window_of(&pane).cloned()
        };
        let (is_there, why_not) = match self {
            Self::Server => (state.is_connected(), "The Rex server is not connected."),
            Self::AllTabs => (
                !workspace.is_for_one_tab(),
                "This window shows only one tab.",
            ),
            Self::Session => (session().is_some(), "There is no session."),
            Self::Sessions => (state.sessions.len() > 1, "There is no other session."),
            Self::Tab => (workspace.current_tab(cx).is_some(), "There is no tab."),
            Self::Tabs => (
                session().is_some_and(|session| session.windows.len() > 1),
                "There is no other tab in this session.",
            ),
            Self::Pane => (workspace.current_pane(cx).is_some(), "There is no pane."),
            Self::Panes => (
                panes().is_some_and(|tab| tab.blocks().count() > 1),
                "There is no other pane in this tab.",
            ),
            Self::NoZoom => (
                workspace.current_pane(cx).is_some_and(|(_, pane)| {
                    panes().is_some_and(|tab| tab.zoomed_with(&pane).is_none())
                }),
                "A zoomed pane fills this tab.",
            ),
            Self::Terminal | Self::CopyMode if workspace.target_is_hidden(cx) => (false, HIDDEN),
            Self::Terminal => (workspace.terminal(cx).is_some(), "There is no terminal."),
            Self::CopyMode => (
                workspace.is_copying(cx),
                "The terminal is not in copy mode.",
            ),
            Self::Finding => (workspace.is_finding(cx), "The find bar is not open."),
            Self::Sidebar => (
                Settings::get(cx).toolbar_placement.is_sidebar(),
                "The tabs are not in a sidebar.",
            ),
            Self::Activity => (
                Settings::get(cx).tab_activity,
                "The activity is off in the settings.",
            ),
            Self::Notice => (
                workspace.notices().read(cx).front().is_some(),
                "There is no notice.",
            ),
            Self::List => (workspace.list_mode().is_some(), "No list is open."),
            Self::Hints => (workspace.has_hints(), "No key is waited for."),
            Self::Mode => (workspace.keys().mode().is_some(), "No mode is on."),
        };
        (!is_there).then_some(why_not)
    }
}
