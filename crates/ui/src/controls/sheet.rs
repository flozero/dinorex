//! A question or a form over a window that waits.

use super::{Button, button};
use crate::theme::shade;
use crate::{Elevation, PillKind, TextRole, Theme, Typography, popup};
use gpui::{
    AnyElement, App, ClickEvent, FocusHandle, IntoElement, KeyDownEvent, ParentElement, RenderOnce,
    SharedString, Styled, Window, div, prelude::*, px,
};
use gpui_base::FocusTrapElement;
use std::rc::Rc;

type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

/// Draw it last, in an element as large as the window. The caller keeps `focus`, gives it the focus
/// when the sheet opens, and gives the focus back when it closes. Tab stays in the sheet.
pub fn sheet(title: impl Into<SharedString>, focus: &FocusHandle) -> Sheet {
    Sheet {
        title: title.into(),
        focus: focus.clone(),
        body: Vec::new(),
        cancel: None,
        main: None,
        is_ready: true,
        is_done: false,
    }
}

#[derive(IntoElement)]
pub struct Sheet {
    title: SharedString,
    focus: FocusHandle,
    body: Vec<AnyElement>,
    cancel: Option<OnClick>,
    main: Option<(SharedString, OnClick)>,
    is_ready: bool,
    is_done: bool,
}

impl Sheet {
    /// For the button Cancel, and Escape.
    pub fn on_cancel(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.cancel = Some(Rc::new(f));
        self
    }

    /// The button that does it. Enter too, while no other control has the focus.
    pub fn main(
        mut self,
        label: impl Into<SharedString>,
        f: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.main = Some((label.into(), Rc::new(f)));
        self
    }

    /// A sheet whose changes are already done: there is nothing to cancel. Escape and the main
    /// button only close it.
    pub fn done(mut self, f: impl Fn(&mut Window, &mut App) + Clone + 'static) -> Self {
        self.is_done = true;
        self.on_cancel(f.clone()).main("Done", f)
    }

    /// False while something is missing: the main button does nothing.
    pub fn ready(mut self, is_ready: bool) -> Self {
        self.is_ready = is_ready;
        self
    }
}

impl ParentElement for Sheet {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}

fn act(f: &OnClick) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let f = f.clone();
    move |_, window, cx| f(window, cx)
}

impl RenderOnce for Sheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::get(cx);
        let line = theme.surfaces.popup_divider;
        let dimmed = shade(if theme.dark { 0.35 } else { 0.2 });
        let line = || div().h(px(1.)).bg(line);
        let is_ready = self.is_ready;
        let cancel = self.cancel.as_ref().filter(|_| !self.is_done);
        let cancel: Option<Button> = cancel.map(|cancel| {
            button("cancel", "Cancel", PillKind::Tinted)
                .large()
                .on_click(act(cancel))
        });
        let main: Option<Button> = self.main.as_ref().map(|(label, main)| {
            button("main", label.clone(), PillKind::Main)
                .large()
                .disabled(!is_ready)
                .on_click(act(main))
        });
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .p(px(12.))
            .children(cancel)
            .children(main);
        let title = div()
            .px(px(16.))
            .py(px(12.))
            .text_role(TextRole::Title)
            .child(self.title);
        let (focus, cancel, main) = (self.focus.clone(), self.cancel, self.main);
        let card = popup(Elevation::Popup, window, cx)
            .w(px(480.))
            .max_w_full()
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let main = main
                    .as_ref()
                    .filter(|_| is_ready && focus.is_focused(window));
                match (event.keystroke.key.as_str(), &cancel, main) {
                    ("escape", Some(cancel), _) => cancel(window, cx),
                    ("enter", _, Some((_, main))) => main(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            })
            .child(title)
            .child(line())
            .child(div().p(px(16.)).children(self.body))
            .child(line())
            .child(footer);
        div()
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(20.))
            .occlude()
            .bg(dimmed)
            .child(card.focus_trap("sheet", &self.focus))
    }
}
