//! The user drags a host to another place, by its heading in the sidebar or its row in the settings.

use super::{Host, HostId, list, shared};
use dinorex_ui::{TextRole, Theme, Typography};
use gpui::{
    App, AppContext, Context, Div, IntoElement, Render, SharedString, Stateful, Window, div,
    prelude::*, px,
};

struct DraggedHost(HostId);

/// What follows the pointer.
struct Name(SharedString);

impl Render for Name {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        div()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .bg(theme.palette.accent_solid)
            .text_color(theme.palette.accent_on_solid)
            .text_role(TextRole::Row)
            .child(self.0.clone())
    }
}

/// This computer stays the first.
pub fn drags(element: Stateful<Div>, host: &Host) -> Stateful<Div> {
    if host.is_here() {
        return element;
    }
    let name = host.name();
    element.on_drag(DraggedHost(host.id.clone()), move |_, _, _, cx| {
        cx.new(|_| Name(name.clone()))
    })
}

/// The host that is dropped there takes the place of this one.
pub fn takes_drop(element: Div, host: &Host, cx: &App) -> Div {
    let accent = Theme::get(cx).palette.accent_solid;
    let id = host.id.clone();
    element
        .drag_over::<DraggedHost>(move |element, _, _, _| {
            element.bg(accent.opacity(0.2)).rounded(px(8.))
        })
        .on_drop(move |dragged: &DraggedHost, _, cx| put(&dragged.0, &id, cx))
}

fn put(host: &HostId, at: &HostId, cx: &mut App) {
    let mut hosts = list(cx).iter();
    let Some(place) = hosts.position(|other| other.id == *at) else {
        return;
    };
    let hosts = shared(cx).clone();
    hosts.update(cx, |hosts, cx| {
        hosts.move_to(host, place.saturating_sub(1), cx)
    });
}
