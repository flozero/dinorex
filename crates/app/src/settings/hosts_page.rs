//! The remote hosts of the user: a card with all of them, and a sheet to add or to change one.

use super::screen::Screen;
use crate::core::Core;
use crate::hosts::{self, Found, HostId, HostStatus, Hosts, Look, SavedHost, Wrong, order};
use dinorex_ui::controls::{
    button, card, card_section, setting_row, sheet, swatches, switch, text_box,
};
use dinorex_ui::settings::{HighlightColor, HostIcon};
use dinorex_ui::{Icon, PillKind, TextRole, Theme, Tooltip, Typography, icon_button};
use gpui::{
    AnyElement, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement,
    Pixels, Render, SharedString, Styled, Subscription, WeakEntity, Window, div, prelude::*, px,
};
use gpui_base::input::{InputEvent, InputState};
use rex_client::Error;

const FIELD: Pixels = px(300.);

pub struct HostsPage {
    screen: WeakEntity<Screen>,
    editor: Option<Editor>,
}

/// The sheet. Nothing changes before its main button.
struct Editor {
    /// `None` for a new one.
    id: Option<HostId>,
    label: Entity<InputState>,
    address: Entity<InputState>,
    /// The place in [`HighlightColor::ALL`]. The first one is the color of the text.
    color: usize,
    /// The place in [`HostIcon::ALL`].
    icon: usize,
    focus: FocusHandle,
    test: Option<Test>,
    _changes: [Subscription; 2],
}

/// A connection made only to see if it works.
struct Test {
    core: Entity<Core>,
    /// What it has found: the client is closed then.
    result: Option<(bool, String)>,
    _news: Subscription,
}

fn change(cx: &mut gpui::App, change: impl FnOnce(&mut Hosts, &mut Context<Hosts>)) {
    let hosts = hosts::shared(cx).clone();
    hosts.update(cx, change);
}

impl HostsPage {
    pub fn new(screen: WeakEntity<Screen>, cx: &mut Context<Self>) -> Self {
        let hosts = hosts::shared(cx).clone();
        cx.observe(&hosts, |_, _, cx| cx.notify()).detach();
        Self {
            screen,
            editor: None,
        }
    }

    /// `id`: the host to change, else a new one.
    pub fn edit(&mut self, id: Option<HostId>, window: &mut Window, cx: &mut Context<Self>) {
        let saved = id.as_ref().and_then(|id| hosts::get(id, cx)?.saved.clone());
        let (label, address) = match &saved {
            Some(saved) => (&*saved.label, &*saved.address),
            None => ("", ""),
        };
        let field =
            |text: &str, hint: &'static str, window: &mut Window, cx: &mut Context<Self>| {
                let text = text.to_owned();
                cx.new(|cx| {
                    let mut field = InputState::new(window, cx).placeholder(hint);
                    field.set_value(text, window, cx);
                    field
                })
            };
        let label = field(label, "The name of the computer", window, cx);
        let address = field(address, "ssh://me@studio", window, cx);
        let follow = |field: &Entity<InputState>, cx: &mut Context<Self>| {
            cx.subscribe_in(field, window, |this, _, event, window, cx| match event {
                InputEvent::Change => {
                    // It was about another address.
                    this.stop_test(cx);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.save(window, cx),
                _ => {}
            })
        };
        let changes = [follow(&label, cx), follow(&address, cx)];
        address.focus_handle(cx).focus(window, cx);
        let color = saved.as_ref().and_then(SavedHost::color);
        let color = HighlightColor::ALL.iter().position(|it| Some(*it) == color);
        let icon = saved.as_ref().map(SavedHost::icon).unwrap_or_default();
        let icon = HostIcon::ALL.iter().position(|it| *it == icon);
        self.editor = Some(Editor {
            id,
            label,
            address,
            color: color.unwrap_or(0),
            icon: icon.unwrap_or(0),
            focus: cx.focus_handle(),
            test: None,
            _changes: changes,
        });
        cx.notify();
    }

    /// The settings have closed.
    pub fn closed(&mut self, cx: &mut Context<Self>) {
        self.stop_test(cx);
        self.editor = None;
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.closed(cx);
        // It fails when the window has closed.
        let _ = self
            .screen
            .update(cx, |screen, cx| screen.focus_handle(cx).focus(window, cx));
        cx.notify();
    }

    fn written(&self, cx: &gpui::App) -> Option<(SharedString, SharedString, Look<'static>)> {
        let editor = self.editor.as_ref()?;
        let color = match editor.color {
            0 => "",
            place => HighlightColor::ALL[place].name(),
        };
        let icon = match editor.icon {
            0 => "",
            place => HostIcon::ALL[place].name(),
        };
        let (label, address) = (editor.label.read(cx), editor.address.read(cx));
        Some((label.value(), address.value(), Look { color, icon }))
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((label, address, look)) = self.written(cx) else {
            return;
        };
        let id = self.editor.as_ref().and_then(|editor| editor.id.clone());
        let hosts = hosts::shared(cx).clone();
        let saved = hosts.update(cx, |hosts, cx| match &id {
            Some(id) => hosts.edit(id, &label, &address, look, cx),
            None => hosts.add(&label, &address, look, cx).map(drop),
        });
        // The sheet says already what is wrong.
        if saved.is_ok() {
            self.close(window, cx);
        }
    }

    pub fn start_test(&mut self, cx: &mut Context<Self>) {
        self.stop_test(cx);
        let Some((_, address, _)) = self.written(cx) else {
            return;
        };
        let Some(core) = hosts::try_address(&address, cx) else {
            return;
        };
        let news = cx.observe(&core, |this, core, cx| this.follow_test(&core, cx));
        if let Some(editor) = &mut self.editor {
            editor.test = Some(Test {
                core,
                result: None,
                _news: news,
            });
        }
        cx.notify();
    }

    #[cfg(test)]
    pub fn test_result(&self) -> Option<(bool, String)> {
        self.editor.as_ref()?.test.as_ref()?.result.clone()
    }

    fn follow_test(&mut self, core: &Entity<Core>, cx: &mut Context<Self>) {
        let status = HostStatus::of(core.read(cx));
        let result = match &status {
            HostStatus::Connecting => return cx.notify(),
            // It said which one it is, and the test wants no more.
            HostStatus::Failed(Error::OtherServer { .. }) => {
                (true, "It works. A Rex server answers.".to_owned())
            }
            HostStatus::Connected => match core.read(cx).state().sessions.len() {
                1 => (true, "It works. There is 1 session.".to_owned()),
                count => (true, format!("It works. There are {count} sessions.")),
            },
            HostStatus::Asks(_) => (
                true,
                "It answers, and ssh has a question. It comes when you connect.".to_owned(),
            ),
            status => (false, status.details().unwrap_or_else(|| status.text())),
        };
        if let Some(test) = self.editor.as_mut().and_then(|it| it.test.as_mut())
            && test.result.is_none()
        {
            test.result = Some(result);
            hosts::close_client(core, cx);
        }
        cx.notify();
    }

    fn stop_test(&mut self, cx: &mut Context<Self>) {
        let test = self.editor.as_mut().and_then(|editor| editor.test.take());
        if let Some(test) = test.filter(|test| test.result.is_none()) {
            hosts::close_client(&test.core, cx);
        }
    }

    fn row(
        &self,
        place: usize,
        id: &HostId,
        last: usize,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let host = hosts::get(id, cx)?;
        let saved: &SavedHost = host.saved.as_ref()?;
        let status = hosts::status(host, cx);
        let theme = Theme::get(cx);
        let color = saved.color().map(|color| color.color(theme));
        let color = color.unwrap_or(theme.surfaces.text_secondary);
        let name = |what: &str| SharedString::from(format!("{what}-{id}"));
        let (up, down, edits) = (id.clone(), id.clone(), id.clone());
        let connects = id.clone();
        let moves = div()
            .flex()
            .child(
                icon_button(name("up"), Icon::ChevronUp)
                    .disabled(place == 0)
                    .tooltip(Tooltip::new("Move Up"))
                    .on_click(move |_, _, cx| {
                        change(cx, |hosts, cx| hosts.move_to(&up, place - 1, cx))
                    }),
            )
            .child(
                icon_button(name("down"), Icon::ChevronDown)
                    .disabled(place == last)
                    .tooltip(Tooltip::new("Move Down"))
                    .on_click(move |_, _, cx| {
                        change(cx, |hosts, cx| hosts.move_to(&down, place + 1, cx))
                    }),
            );
        let edit = button(name("edit"), "Edit…", PillKind::Quiet).on_click(
            cx.listener(move |this, _, window, cx| this.edit(Some(edits.clone()), window, cx)),
        );
        let is_on = !saved.disconnected;
        let connected = switch(name("connected"), is_on)
            .name(format!("Connect {}", host.name()))
            .on_change(move |on, _, cx| {
                change(cx, |hosts, cx| match on {
                    true => hosts.connect(&connects, cx),
                    false => hosts.disconnect(&connects, cx),
                })
            });
        let retries = id.clone();
        let retry = status.can_retry().then(|| {
            button(name("retry"), "Retry", PillKind::Quiet)
                .on_click(move |_, _, cx| change(cx, |hosts, cx| hosts.retry(&retries, cx)))
        });
        let asks = id.clone();
        let answer = (status.needs_user() && !status.can_retry()).then(|| {
            let label = match status {
                HostStatus::Failed(_) => "Details…",
                _ => "Answer…",
            };
            button(name("answer"), label, PillKind::Quiet)
                .on_click(move |_, _, cx| hosts::show(&asks, cx))
        });
        let icon = host.icon().view(px(14.)).text_color(color);
        let controls = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon)
            .children(retry)
            .children(answer)
            .child(moves)
            .child(edit)
            .child(connected);
        let row = setting_row(host.name())
            .about(format!("{} · {}", saved.address, status.text()))
            .control(controls);
        let row = order::takes_drop(div().child(row), host, cx);
        let row = order::drags(row.id(name("row")), host);
        Some(row.into_any_element())
    }

    /// The sheet, over the whole panel.
    pub fn over(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let editor = self.editor.as_ref()?;
        let (label, address, _) = self.written(cx)?;
        let hosts = hosts::shared(cx).read(cx);
        let wrong = hosts.check(editor.id.as_ref(), &label, &address).err();
        let is_ready = wrong.is_none();
        let theme = Theme::get(cx);
        let (quiet, bad) = (theme.surfaces.text_secondary, theme.palette.danger);
        let test = editor.test.as_ref();
        let (color, text) = match (&wrong, test.map(|test| &test.result)) {
            // Nothing is written yet.
            _ if address.trim().is_empty() => (quiet, "ssh:// uses your own ssh settings.".into()),
            (Some(Wrong::Address(why) | Wrong::Label(why)), _) => (bad, why.clone()),
            (None, Some(None)) => (quiet, "Connecting…".into()),
            (None, Some(Some((true, text)))) => (quiet, text.clone()),
            (None, Some(Some((false, text)))) => (bad, text.clone()),
            (None, None) => (quiet, String::new()),
        };
        let colors: Vec<_> = HighlightColor::CHOICES
            .iter()
            .zip(HighlightColor::ALL)
            .map(|(choice, color)| match color {
                HighlightColor::Accent => ("None", quiet),
                color => (choice.label, color.color(theme)),
            })
            .collect();
        let page = cx.weak_entity();
        let colors = swatches("host-color", colors, editor.color).on_change(move |place, _, cx| {
            // It fails when the window has closed.
            let _ = page.update(cx, |this, cx| {
                if let Some(editor) = &mut this.editor {
                    editor.color = place;
                }
                cx.notify();
            });
        });
        let icons = HostIcon::CHOICES.iter().zip(HostIcon::ALL).enumerate();
        let icons = icons.map(|(place, (choice, icon))| {
            icon_button(("host-icon", place), hosts::drawing(*icon))
                .active(place == editor.icon)
                .tooltip(Tooltip::new(choice.label))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(editor) = &mut this.editor {
                        editor.icon = place;
                    }
                    cx.notify();
                }))
        });
        let icons: Vec<_> = icons.collect();
        let icons = div().flex().gap(px(4.)).children(icons);
        let test = button("test-host", "Test", PillKind::Quiet)
            .disabled(!is_ready)
            .on_click(cx.listener(|this, _, _, cx| this.start_test(cx)));
        let remove = editor.id.clone().map(|id| {
            button("remove-host", "Remove Host…", PillKind::Danger).on_click(
                cx.listener(move |this, _, window, cx| this.ask_remove(id.clone(), window, cx)),
            )
        });
        let (name_field, address_field) = (editor.label.clone(), editor.address.clone());
        let title = match editor.id {
            Some(_) => "Edit Remote Host",
            None => "Add Remote Host",
        };
        let main = if editor.id.is_some() { "Save" } else { "Add" };
        let (cancels, saves) = (cx.weak_entity(), cx.weak_entity());
        let focus = editor.focus.clone();
        let rows = card()
            .child(setting_row("Address").control(text_box(&address_field, FIELD, window, cx)))
            .child(setting_row("Name").control(text_box(&name_field, FIELD, window, cx)))
            .child(setting_row("Color").control(colors))
            .child(setting_row("Icon").control(icons));
        let about = div()
            .id("host-problem")
            .max_h(px(110.))
            .min_h(px(16.))
            .overflow_y_scroll()
            .px(px(10.))
            .text_role(TextRole::Caption)
            .text_color(color)
            .child(text);
        let sheet = sheet(title, &focus)
            .ready(is_ready)
            .on_cancel(move |window, cx| {
                let _ = cancels.update(cx, |this, cx| this.close(window, cx));
            })
            .main(main, move |window, cx| {
                let _ = saves.update(cx, |this, cx| this.save(window, cx));
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(rows)
                    .child(about)
                    .child(div().flex().gap(px(8.)).child(test).children(remove)),
            );
        Some(sheet)
    }

    fn ask_remove(&mut self, id: HostId, window: &mut Window, cx: &mut Context<Self>) {
        let name = hosts::name_of(&id, cx);
        self.close(window, cx);
        let question = super::screen::Question {
            title: format!("Remove {name}?").into(),
            text: "Its sessions go on over there.".into(),
            button: "Remove".into(),
            act: std::rc::Rc::new(move |_, cx| change(cx, |hosts, cx| hosts.remove(&id, cx))),
        };
        // The panel is in the middle of its own update when a click comes from it.
        let screen = self.screen.clone();
        window.defer(cx, move |window, cx| {
            let _ = screen.update(cx, |screen, cx| screen.ask(question, window, cx));
        });
    }
}

impl Render for HostsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ids: Vec<_> = hosts::list(cx)
            .iter()
            .skip(1)
            .map(|it| it.id.clone())
            .collect();
        let last = ids.len().saturating_sub(1);
        let rows = ids.iter().enumerate();
        let rows = rows.filter_map(|(place, id)| self.row(place, id, last, cx));
        let mut hosts = card().children(rows);
        if let Some(problem) = hosts::shared(cx).read(cx).problem() {
            hosts = hosts.child(setting_row("hosts.json has a mistake").about(problem.to_owned()));
        }
        let add = button("add-host", "Add…", PillKind::Quiet)
            .on_click(cx.listener(|this, _, window, cx| this.edit(None, window, cx)));
        let hosts = hosts.child(
            setting_row("Add a remote host")
                .about("Another computer that has Rex. Its sessions come beside yours.")
                .control(add),
        );
        let found = hosts::found(cx).into_iter().enumerate();
        let found = found.map(|(place, found)| {
            let title = match found.name.is_empty() {
                true => found.address.clone(),
                false => found.name.clone(),
            };
            let address = found.address.clone();
            let add =
                button(("add-found", place), "Add", PillKind::Quiet).on_click(move |_, _, cx| {
                    let Found { name, address } = found.clone();
                    // The list has only what can be added.
                    change(cx, |hosts, cx| {
                        let _ = hosts.add(&name, &address, Look::default(), cx);
                    })
                });
            setting_row(title).about(address).control(add)
        });
        let found: Vec<_> = found.collect();
        let found = (!found.is_empty())
            .then(|| card_section("Known to the rex Command", card().children(found)));
        div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(card_section("Hosts", hosts))
            .children(found)
    }
}
