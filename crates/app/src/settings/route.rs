//! Where the user is in the settings, and where they were.

use dinorex_ui::settings::list::{self, Page, Setting};

/// A page, and the setting to show on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Route {
    pub page: Page,
    pub setting: Option<&'static str>,
}

impl From<Page> for Route {
    fn from(page: Page) -> Self {
        Self {
            page,
            setting: None,
        }
    }
}

impl From<&'static Setting> for Route {
    fn from(setting: &'static Setting) -> Self {
        let page = list::section_of(setting).map_or(Page::General, |section| section.page);
        Self {
            page,
            setting: Some(setting.name),
        }
    }
}

impl Route {
    /// From the name of a page, the name of a setting, or a link such as
    /// `settings/terminal/cursor`. `None` when nothing has this name.
    pub fn named(name: &str) -> Option<Self> {
        let name = name.trim_matches('/');
        let name = name.strip_prefix("settings/").unwrap_or(name);
        if let Some(setting) = list::find(name).filter(|setting| setting.is_ready()) {
            return Some(setting.into());
        }
        let (page, section) = name.split_once('/').unwrap_or((name, ""));
        let page = Page::all().find(|other| other.name() == page && other.is_ready())?;
        if section.is_empty() {
            return Some(page.into());
        }
        let section = section.replace(['-', '_'], " ");
        let found = list::sections()
            .find(|other| other.page == page && other.title.to_lowercase() == section)?;
        let first = found.settings.iter().find(|setting| setting.is_ready())?;
        Some(first.into())
    }
}

/// The pages in the order they were seen. It is never empty.
#[derive(Debug)]
pub struct History {
    routes: Vec<Route>,
    current: usize,
}

impl History {
    pub fn new(route: Route) -> Self {
        Self {
            routes: vec![route],
            current: 0,
        }
    }

    pub fn now(&self) -> Route {
        self.routes[self.current]
    }

    /// Goes there, and forgets what was forward.
    pub fn visit(&mut self, route: Route) {
        if self.now().page == route.page {
            self.routes[self.current] = route;
            return;
        }
        self.routes.truncate(self.current + 1);
        self.routes.push(route);
        self.current += 1;
    }

    pub fn can_step(&self, forward: bool) -> bool {
        match forward {
            true => self.current + 1 < self.routes.len(),
            false => self.current > 0,
        }
    }

    pub fn step(&mut self, forward: bool) {
        if self.can_step(forward) {
            match forward {
                true => self.current += 1,
                false => self.current -= 1,
            }
            // Only a link shows a setting, once.
            self.routes[self.current].setting = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_links_are_found() {
        let named = |name| Route::named(name);
        assert_eq!(named("themes"), Some(Page::Themes.into()));
        let size = named("terminal.typography.size").unwrap();
        assert_eq!(size.page, Page::Terminal);
        assert_eq!(size.setting, Some("terminal.typography.size"));
        let cursor = named("settings/terminal/cursor").unwrap();
        assert_eq!(cursor.setting, Some("terminal.cursor.style"));
        assert_eq!(named("terminal/nothing"), None);
        // Nothing is on this page yet.
        assert_eq!(named("quick_terminal"), None);
    }

    #[test]
    fn a_new_page_forgets_the_ones_forward() {
        let mut history = History::new(Page::General.into());
        history.visit(Page::Themes.into());
        history.visit(Page::Terminal.into());
        history.step(false);
        assert_eq!(history.now().page, Page::Themes);
        assert!(history.can_step(true));
        history.visit(Page::Server.into());
        assert!(!history.can_step(true));
        history.step(false);
        history.step(false);
        history.step(false);
        assert_eq!(history.now().page, Page::General);
    }
}
