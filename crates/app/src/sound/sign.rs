//! What says that the microphone or the speaker is open, in every window. A click closes it.

use crate::core::Core;
use crate::hosts;
use dinorex_ui::{Elevation, Icon, TextRole, Theme, Tooltip, Typography, popup};
use gpui::{AnyElement, App, Pixels, SharedString, Window, div, prelude::*, px};
use rex_client::SessionId;

const HEIGHT: Pixels = px(22.);
const ICON: Pixels = px(12.);

struct Sign {
    is_microphone: bool,
    text: SharedString,
}

/// Of every host: a window that shows another one must say it too.
fn found(cx: &App) -> Vec<Sign> {
    let cores = hosts::cores(cx);
    cores.flat_map(|core| of_host(core.read(cx), cx)).collect()
}

/// From what the client really has open, not from what was asked for.
fn of_host(core: &Core, cx: &App) -> Vec<Sign> {
    let state = core.state();
    let host = hosts::has_remote(cx).then(|| hosts::name_of(core.host(), cx));
    let name = |session: &SessionId| {
        let session = state.session(session);
        let name = session.map_or("A session", |session| &session.label);
        let name = match &host {
            Some(host) => format!("{name} on {host}"),
            None => name.to_owned(),
        };
        name.replace(char::is_control, " ")
    };
    let sound = &state.sound;
    let microphone = sound.microphone.as_ref().map(|session| Sign {
        is_microphone: true,
        text: format!("{} hears you", name(session)).into(),
    });
    let speaker = sound.speaker.as_ref().map(|session| Sign {
        is_microphone: false,
        text: format!("{} plays here", name(session)).into(),
    });
    microphone.into_iter().chain(speaker).collect()
}

#[cfg(test)]
pub fn texts(cx: &App) -> Vec<SharedString> {
    found(cx).into_iter().map(|sign| sign.text).collect()
}

/// `None` when nothing is open.
pub fn signs(window: &Window, cx: &App) -> Option<AnyElement> {
    let signs = found(cx);
    if signs.is_empty() {
        return None;
    }
    let row = div().flex().max_w_full().gap(px(6.));
    let signs = signs.into_iter().map(|sign| pill(sign, window, cx));
    Some(row.children(signs).into_any_element())
}

fn pill(sign: Sign, window: &Window, cx: &App) -> impl IntoElement {
    let theme = Theme::get(cx);
    let is_microphone = sign.is_microphone;
    let (icon, color, id, label) = match is_microphone {
        true => (
            Icon::Microphone,
            theme.palette.danger,
            "microphone-sign",
            "Close Microphone",
        ),
        false => (
            Icon::Speaker,
            theme.surfaces.text_secondary,
            "speaker-sign",
            "Close Speaker",
        ),
    };
    popup(Elevation::Popup, window, cx)
        .id(id)
        .occlude()
        .flex()
        .items_center()
        .min_w_0()
        .h(HEIGHT)
        .gap(px(5.))
        .px(px(8.))
        .rounded(HEIGHT / 2.)
        .text_role(TextRole::Caption)
        .text_color(color)
        .child(icon.view(ICON).text_color(color))
        .child(div().min_w_0().truncate().child(sign.text))
        .child(Icon::Close.view(ICON).text_color(color))
        .tooltip(Tooltip::new(label).build())
        .on_click(move |_, _, cx| super::close(is_microphone, cx))
}
