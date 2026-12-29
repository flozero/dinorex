//! The field that filters the tabs of the sidebar.

use super::Workspace;
use dinorex_ui::Settings;
use gpui::{AppContext, Context, Entity, Focusable, Subscription, Window};
use gpui_base::input::{InputEvent, InputState};

pub struct Filter {
    pub input: Entity<InputState>,
    /// The field is wide open, not a round button.
    pub open: bool,
    _events: Subscription,
}

impl Filter {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter tabs…"));
        let events = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => this.go_to_first_match(window, cx),
            InputEvent::Blur => this.leave_filter(cx),
            _ => {}
        });
        Self {
            input,
            open: false,
            _events: events,
        }
    }
}

impl Workspace {
    pub fn filter(&self) -> &Filter {
        &self.filter
    }

    pub fn filter_text(&self, cx: &gpui::App) -> String {
        self.filter.input.read(cx).value().trim().to_lowercase()
    }

    /// With a bar, the filter is the one of the activity.
    pub fn focus_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = Settings::get(cx);
        if settings.tab_activity && !settings.toolbar_placement.is_sidebar() {
            return self.show_activity(window, cx);
        }
        self.open_sidebar(cx);
        self.filter.open = true;
        self.filter.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    /// The pointer opens the field too, and closes it when nothing is written in it.
    pub fn hover_filter(&mut self, hovered: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.filter.open = hovered || self.filter_is_used(window, cx);
        cx.notify();
    }

    fn filter_is_used(&self, window: &Window, cx: &gpui::App) -> bool {
        let input = self.filter.input.read(cx);
        !input.value().is_empty() || input.focus_handle(cx).is_focused(window)
    }

    fn leave_filter(&mut self, cx: &mut Context<Self>) {
        self.filter.open = !self.filter_text(cx).is_empty();
        cx.notify();
    }

    pub fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.filter.input.clone();
        input.update(cx, |input, cx| input.set_value("", window, cx));
        self.filter.open = false;
        self.take_focus(window, cx);
        cx.notify();
    }

    fn go_to_first_match(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let filter = self.filter_text(cx);
        if self.is_activity_in_sidebar(cx) {
            let groups = self.activity(&filter, cx);
            if let Some(entry) = groups.first().and_then(|group| group.entries.first()) {
                self.go_to_pane(&entry.session, &entry.pane, cx);
                self.clear_filter(window, cx);
            }
            return;
        }
        let core = self.core.read(cx);
        let sessions = &core.state().sessions;
        let found = sessions.iter().find_map(|session| {
            let tab = session
                .windows
                .iter()
                .find(|tab| matches(&core.tab(tab).title.plain(), &session.label, &filter))?;
            Some((session.id.clone(), tab.id.clone()))
        });
        if let Some((session, tab)) = found {
            self.go_to(&session, &tab, cx);
            self.clear_filter(window, cx);
        }
    }
}

/// Whether a tab stays when this is written in the filter. The name of its session counts too.
pub fn matches(title: &str, session: &str, filter: &str) -> bool {
    title.to_lowercase().contains(filter) || session.to_lowercase().contains(filter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_tabs_by_title_or_session() {
        assert!(matches("Neovim ~/api", "work", "neo"));
        assert!(matches("Neovim ~/api", "Work", "work"));
        assert!(!matches("Neovim ~/api", "work", "zsh"));
        assert!(matches("anything", "", ""));
    }
}
