//! The panel: the list of pages, and the page.

use super::access::Access;
use super::agent_status::AgentStatus;
use super::controls::Fields;
use super::diagnostics_page::DiagnosticsPage;
use super::hosts_page::HostsPage;
use super::nav::beside;
use super::origins::Origins;
use super::route::{History, Route};
use super::server_page::ServerPage;
use super::shortcuts_page::ShortcutsPage;
use super::theme_editor::ThemeEditor;
use crate::agents;
use crate::core::Core;
use crate::window_frame::content_size;
use crate::workspace::Workspace;
use dinorex_ui::controls::{button, card, move_focus, search_box, sheet};
use dinorex_ui::settings::list::Page;
use dinorex_ui::{
    Elevation, Fonts, Icon, PillKind, Settings, ShowBar, Store, Target, TextRole, Theme, Themes,
    Tooltip, Typography, icon_button, popup, scroll_bar,
};
use gpui::{
    App, AppContext, Context, Entity, ExternalPaths, FocusHandle, Focusable, IntoElement,
    KeyDownEvent, Modifiers, ParentElement, Pixels, Render, ScrollHandle, SharedString, Size,
    Styled, Task, WeakEntity, Window, div, point, prelude::*, px,
};
use gpui_base::FocusTrapElement;
use gpui_base::input::{InputEvent, InputState};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

const WIDTH: Pixels = px(740.);
const HEIGHT: Pixels = px(640.);
/// Around the panel, in a small window.
const MARGIN: Pixels = px(14.);
const SIDE: Pixels = px(215.);
const SIDE_INSET: Pixels = px(10.);
/// The list of pages when only the icons fit.
const NARROW_SIDE: Pixels = px(52.);
/// Less than this has no room for the names of the pages.
const NARROW: Pixels = px(600.);
const HEADER: Pixels = px(52.);
pub const INSET: Pixels = px(20.);

/// A setting that the user was looking for stays marked this long.
const MARKED: Duration = Duration::from_millis(1800);

/// The panel in a window of this size.
pub fn size(window: Size<Pixels>) -> Size<Pixels> {
    Size {
        width: WIDTH.min(window.width - MARGIN * 2.),
        height: HEIGHT.min(window.height - MARGIN * 2.),
    }
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// Asked before something that cannot be undone.
pub struct Question {
    pub title: SharedString,
    pub text: SharedString,
    pub button: SharedString,
    pub act: Act,
}

pub struct Screen {
    pub(super) workspace: WeakEntity<Workspace>,
    pub(super) core: Entity<Core>,
    focus: FocusHandle,
    search: Entity<InputState>,
    history: History,
    scrolls: HashMap<Page, ScrollHandle>,
    found_scroll: ScrollHandle,
    pub(super) fields: Fields,
    /// The place of the result that Enter has reached.
    pub(super) result: Option<usize>,
    /// The setting to mark, and its row once it is drawn.
    pub(super) marked: Option<&'static str>,
    pub(super) marked_row: Target,
    unmark: Option<Task<()>>,
    question: Option<Question>,
    question_focus: FocusHandle,
    pub(super) server: Entity<ServerPage>,
    pub(super) access: Entity<Access>,
    pub(super) hosts: Entity<HostsPage>,
    pub(super) agent: Entity<AgentStatus>,
    pub(super) diagnostics: Entity<DiagnosticsPage>,
    pub(super) origins: Entity<Origins>,
    pub(super) shortcuts: Entity<ShortcutsPage>,
    pub(crate) editor: Option<Entity<ThemeEditor>>,
    /// Why an import or a file did not work.
    pub(crate) problem: Option<SharedString>,
}

impl Focusable for Screen {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Screen {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        core: Entity<Core>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search Settings"));
        cx.subscribe_in(&search, window, |this, _, event, window, cx| match event {
            InputEvent::Change => {
                this.result = None;
                this.found_scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
            InputEvent::PressEnter { shift, .. } => this.next_result(!shift, window, cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
            _ => {}
        })
        .detach();
        cx.observe_global::<Settings>(|_, cx| cx.notify()).detach();
        cx.observe_global::<Themes>(|_, cx| cx.notify()).detach();
        cx.observe_global::<Store>(|_, cx| cx.notify()).detach();
        cx.observe_global::<Fonts>(|_, cx| cx.notify()).detach();
        cx.observe_window_bounds(window, |_, _, cx| cx.notify())
            .detach();
        // The list of pages says whether the server is there.
        cx.observe(&core, |_, _, cx| cx.notify()).detach();
        let agents = agents::shared(cx).clone();
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        let screen = cx.weak_entity();
        let access = cx.new(|cx| Access::new(screen.clone(), core.clone(), cx));
        cx.observe(&access, |_, _, cx| cx.notify()).detach();
        let hosts = cx.new(|cx| HostsPage::new(screen.clone(), cx));
        cx.observe(&hosts, |_, _, cx| cx.notify()).detach();
        let origins = cx.new(|cx| Origins::new(screen.clone(), core.clone(), window, cx));
        cx.observe(&origins, |_, _, cx| cx.notify()).detach();
        let shortcuts = cx.new(|cx| ShortcutsPage::new(screen, window, cx));
        cx.observe(&shortcuts, |_, _, cx| cx.notify()).detach();
        Self {
            server: cx.new(|cx| ServerPage::new(workspace.clone(), core.clone(), cx)),
            access,
            origins,
            hosts,
            agent: cx.new(|_| AgentStatus::default()),
            diagnostics: cx.new(|_| DiagnosticsPage::new(core.clone())),
            shortcuts,
            workspace,
            core,
            focus: cx.focus_handle(),
            search,
            history: History::new(Page::General.into()),
            scrolls: HashMap::new(),
            found_scroll: ScrollHandle::new(),
            fields: Fields::default(),
            result: None,
            marked: None,
            marked_row: Target::default(),
            unmark: None,
            question: None,
            question_focus: cx.focus_handle(),
            editor: None,
            problem: None,
        }
    }

    #[cfg(test)]
    pub fn hosts(&self) -> &Entity<HostsPage> {
        &self.hosts
    }

    pub fn page(&self) -> Page {
        self.history.now().page
    }

    /// The editor takes the place of the page of themes. It waits while another one is on screen.
    fn editing(&self) -> Option<&Entity<ThemeEditor>> {
        self.editor.as_ref().filter(|_| self.page() == Page::Themes)
    }

    pub fn opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        // It was left as it is by a click outside.
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| editor.show(cx));
        }
        self.entered(window, cx);
        self.search.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    pub fn closed(&mut self, cx: &mut Context<Self>) {
        self.question = None;
        self.shortcuts.update(cx, |page, cx| page.stop(cx));
        self.hosts.update(cx, |page, cx| page.closed(cx));
        self.agent.update(cx, |agent, _| agent.closed());
        self.access.update(cx, |page, cx| page.closed(cx));
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| editor.hide(cx));
        }
        dinorex_ui::cancel_preview(cx);
    }

    /// Shows a page, and marks the setting of the route.
    pub fn go(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.history.visit(route);
        self.entered(window, cx);
        if let Some(name) = route.setting {
            self.mark(name, window, cx);
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.history.step(forward);
        self.problem = None;
        cx.notify();
    }

    fn entered(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.problem = None;
        if self.page() == Page::Server {
            self.server.update(cx, |page, cx| page.ask(cx));
        }
        if self.page() == Page::Integrations {
            let agents = agents::shared(cx).clone();
            agents.update(cx, |agents, cx| agents.look(cx));
        }
    }

    /// Marks a setting for a moment, and scrolls to it.
    pub(super) fn mark(&mut self, name: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.marked = Some(name);
        self.marked_row = Target::default();
        self.show_marked(window, cx);
        self.unmark = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MARKED).await;
            // It fails when the window has closed.
            let _ = this.update(cx, |this, cx| {
                this.marked = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Scrolls to the marked row once it is drawn. A window that opens takes a few frames.
    fn show_marked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scroll = self.scroll(cx);
        cx.on_next_frame(window, move |this, window, cx| {
            let (view, row) = (scroll.bounds(), this.marked_row.bounds());
            let Some(row) = row else {
                if this.marked.is_some() {
                    this.show_marked(window, cx);
                }
                return;
            };
            if !view.contains(&row.center()) {
                let middle = scroll.offset().y - (row.center().y - view.center().y);
                let end = -scroll.max_offset().y;
                scroll.set_offset(point(px(0.), middle.clamp(end, px(0.))));
                cx.notify();
            }
        });
    }

    fn scroll(&mut self, cx: &App) -> ScrollHandle {
        match self.is_searching(cx) {
            true => self.found_scroll.clone(),
            false => self.scrolls.entry(self.page()).or_default().clone(),
        }
    }

    /// The field that finds something on this page.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.page() {
            Page::Shortcuts if !self.is_searching(cx) => {
                self.shortcuts.update(cx, |page, cx| page.find(window, cx))
            }
            _ => {
                self.search.focus_handle(cx).focus(window, cx);
                self.search
                    .update(cx, |search, cx| search.select_all(window, cx));
            }
        }
    }

    pub fn searched(&self, cx: &App) -> SharedString {
        self.search.read(cx).value().trim().to_owned().into()
    }

    pub fn is_searching(&self, cx: &App) -> bool {
        !self.searched(cx).is_empty()
    }

    pub fn search_for(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.search
            .update(cx, |search, cx| search.set_value(text, window, cx));
        self.search.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    #[cfg(test)]
    pub fn origins(&self) -> &Entity<Origins> {
        &self.origins
    }

    /// The text of the question on screen.
    #[cfg(test)]
    pub fn asks(&self) -> Option<SharedString> {
        Some(self.question.as_ref()?.text.clone())
    }

    pub fn ask(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        self.question = Some(question);
        self.question_focus.focus(window, cx);
        cx.notify();
    }

    fn question(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let question = self.question.as_ref()?;
        let act = question.act.clone();
        let answer = |act: Option<Act>, cx: &mut Context<Self>| {
            let screen = cx.weak_entity();
            move |window: &mut Window, cx: &mut App| {
                // It fails when the window has closed.
                let _ = screen.update(cx, |screen, cx| {
                    screen.question = None;
                    screen.focus.focus(window, cx);
                    cx.notify();
                });
                if let Some(act) = &act {
                    act(window, cx);
                }
            }
        };
        // It can be a few lines, unlike the title of a row.
        let text = card().child(div().px(px(10.)).py(px(9.)).child(question.text.clone()));
        Some(
            sheet(question.title.clone(), &self.question_focus)
                .on_cancel(answer(None, cx))
                .main(question.button.clone(), answer(Some(act), cx))
                .child(text),
        )
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            // It fails when the window has closed.
            let _ = workspace.update(cx, |workspace, cx| workspace.close_settings(window, cx));
        });
    }

    /// Before the fields, that would use these keys themselves.
    fn key_before(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let search = self.search.focus_handle(cx);
        let keys = &event.keystroke;
        // The terminal needs Ctrl+F, but there is none here.
        if keys.key == "f" && keys.modifiers == Modifiers::control() {
            self.find(window, cx);
            return cx.stop_propagation();
        }
        if !search.is_focused(window) || keys.modifiers.modified() {
            return;
        }
        match keys.key.as_str() {
            "down" | "up" => self.walk(keys.key == "down", window, cx),
            _ => return,
        }
        search.focus(window, cx);
        cx.stop_propagation();
    }

    /// To the next result, or to the next page.
    pub(super) fn walk(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        match self.is_searching(cx) {
            true => self.next_result(forward, window, cx),
            false => self.go(beside(self.page(), forward).into(), window, cx),
        }
    }

    /// What no control has taken.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let is_plain = !keys.modifiers.modified();
        match keys.key.as_str() {
            "tab" => move_focus(!keys.modifiers.shift, window, cx),
            "escape" if is_plain && self.is_searching(cx) => self.search_for("", window, cx),
            "z" if keys.modifiers == Modifiers::control() => {
                if let Some(editor) = self.editing().cloned() {
                    editor.update(cx, |editor, cx| editor.undo(window, cx));
                }
            }
            "escape" if is_plain && self.editing().is_some() => {
                self.ask_to_close_editor(window, cx)
            }
            "escape" if is_plain => self.close(window, cx),
            "down" | "up" if is_plain && self.focus.is_focused(window) => {
                self.walk(keys.key == "down", window, cx)
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn header(&self, is_narrow: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let step = |forward: bool, cx: &mut Context<Self>| {
            let (id, icon, name) = match forward {
                true => ("forward", Icon::ChevronRight, "Forward"),
                false => ("back", Icon::ChevronLeft, "Back"),
            };
            icon_button(id, icon)
                .page()
                .disabled(!self.history.can_step(forward))
                .tooltip(Tooltip::new(name))
                .on_click(cx.listener(move |this, _, _, cx| this.step(forward, cx)))
        };
        let title = match (self.is_searching(cx), self.editing()) {
            (true, _) => SharedString::from("Search"),
            (false, Some(_)) => "Edit Theme".into(),
            (false, None) => self.page().title().into(),
        };
        let close = icon_button("close", Icon::Close)
            .page()
            .tooltip(Tooltip::new("Close Settings"))
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let left = if is_narrow { px(10.) } else { INSET - px(4.) };
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(HEADER)
            .pl(left)
            .pr(px(14.))
            .child(step(false, cx))
            .child(step(true, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(px(8.))
                    .truncate()
                    .text_role(TextRole::Title)
                    .child(title),
            )
            .child(close)
    }

    fn side(
        &self,
        is_narrow: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let width = if is_narrow { NARROW_SIDE } else { SIDE };
        let search =
            (!is_narrow).then(|| search_box(&self.search, SIDE - SIDE_INSET * 2., window, cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(16.))
            .w(width)
            .h_full()
            .p(SIDE_INSET)
            .bg(Theme::get(cx).surfaces.page_side)
            .children(search)
            .child(self.nav(is_narrow, cx))
    }

    /// The page, with what is on it. Some pages scroll themselves.
    fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        if !self.is_searching(cx) {
            if let Some(editor) = self.editing() {
                return editor.clone().into_any_element();
            }
            if self.page() == Page::Shortcuts {
                return self.shortcuts.clone().into_any_element();
            }
        }
        let scroll = self.scroll(cx);
        let search = self.searched(cx);
        let cards = match search.is_empty() {
            true => self.cards(window, cx),
            false => self.found(&search, window, cx),
        };
        let page = div()
            .id("page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(22.))
                    .px(INSET)
                    .pt(px(2.))
                    .pb(INSET)
                    .children(cards),
            );
        scroll_bar("bar", page, &scroll, ShowBar::Always, cx)
            .size_full()
            .into_any_element()
    }
}

impl Render for Screen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_narrow = size(content_size(window)).width < NARROW;
        let side = self.side(is_narrow, window, cx);
        let header = self.header(is_narrow, cx);
        let search = is_narrow.then(|| {
            let width = size(content_size(window)).width - NARROW_SIDE - INSET * 2.;
            let search = search_box(&self.search, width, window, cx);
            div().flex_none().px(INSET).pb(px(12.)).child(search)
        });
        let content = self.content(window, cx);
        let question = self.question(cx);
        let over = self.shortcuts.update(cx, |page, cx| page.over(window, cx));
        let host = self.hosts.update(cx, |page, cx| page.over(window, cx));
        let access = self.access.update(cx, |page, cx| page.over(window, cx));
        let surfaces = &Theme::get(cx).surfaces;
        popup(Elevation::Palette, window, cx)
            .relative()
            .flex()
            .size_full()
            .bg(surfaces.page)
            .text_color(surfaces.text)
            .text_role(TextRole::Row)
            .capture_key_down(cx.listener(Self::key_before))
            .on_key_down(cx.listener(Self::key))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                this.import_themes(files.paths(), window, cx)
            }))
            .child(side)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(header)
                    .children(search)
                    .child(div().flex_1().min_h_0().child(content)),
            )
            .children(over)
            .children(host)
            .children(access)
            .children(question)
            .focus_trap("settings", &self.focus)
    }
}

/// A small button at the end of a row.
pub fn row_button(
    id: &'static str,
    label: &'static str,
    act: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    button(id, label, PillKind::Quiet).on_click(move |_, window, cx| act(window, cx))
}
