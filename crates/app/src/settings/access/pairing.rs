//! Pairing: another device reads a code with its camera, then the user compares six digits. The
//! link in the code is a secret. It is only in the memory of this sheet.

use super::Access;
use dinorex_ui::controls::{button, card, card_section, setting_row, sheet};
use dinorex_ui::{PillKind, QrCode, TextRole, Theme, Typography};
use gpui::{
    AnyElement, ClipboardItem, Context, FocusHandle, IntoElement, ParentElement, Pixels, Styled,
    Window, div, px,
};
use serde::Deserialize;
use serde_json::json;
use std::time::{Duration, Instant};

const CODE: Pixels = px(240.);
/// An Enter that was for the sheet before must not accept a device that has just asked.
const TIME_TO_READ: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Pairing {
    error: Option<String>,
    /// Until when a new device can ask.
    open_until: Option<String>,
    request: Option<Request>,
    devices: Option<Vec<Device>>,
}

/// A device that waits for an answer. It chose its name, which proves nothing.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Request {
    device_id: String,
    #[serde(default)]
    name: String,
    code: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Device {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    connected: bool,
}

pub struct PairingSheet {
    focus: FocusHandle,
    step: Step,
    /// Since when this device is on screen.
    asked: Option<(String, Instant)>,
}

enum Step {
    /// The server comes online. It can take half a minute.
    Starting,
    Shows(Link),
    Failed(String),
    Paired(String),
}

/// Not `Debug`: it must not be in a log.
struct Link {
    text: String,
    code: Option<QrCode>,
}

fn device_name(name: &str) -> String {
    match name.trim() {
        "" => "A device".into(),
        name => crate::untrusted::clean(name, 40),
    }
}

/// `482913` is easier to compare as `482 913`.
fn readable(code: &str) -> String {
    match code.split_at_checked(3) {
        Some((start, end)) if code.chars().count() == 6 => format!("{start} {end}"),
        _ => code.to_owned(),
    }
}

impl Access {
    pub(super) fn pairing_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pairing = self.status.pairing.as_ref()?;
        let pair = button("pair", "Pair…", PillKind::Quiet)
            .on_click(cx.listener(|this, _, window, cx| this.start_pairing(window, cx)));
        let pair = setting_row("Pair a device")
            .about("A phone or another computer reads a code. No account is needed.")
            .control(pair);
        let devices = pairing.devices.iter().flatten().map(|device| {
            let name = device_name(&device.name);
            let (id, title) = (device.id.clone(), format!("Remove {name}?"));
            let remove = button(format!("remove-{id}"), "Remove…", PillKind::Quiet);
            let remove = remove.on_click(cx.listener(move |this, _, window, cx| {
                let id = id.clone();
                this.ask(
                    title.clone(),
                    "It must pair again to come back.",
                    "Remove",
                    move |this, cx| {
                        let device = json!({"device_id": id});
                        this.call("server.pairing.remove", device, cx)
                    },
                    window,
                    cx,
                )
            }));
            let about = if device.connected {
                "Connected"
            } else {
                "Not connected"
            };
            setting_row(name).about(about).control(remove)
        });
        let devices: Vec<_> = devices.collect();
        let rows = card().child(pair).children(devices);
        Some(card_section("Paired devices", rows).into_any_element())
    }

    pub fn start_pairing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.sheet = Some(PairingSheet {
            focus,
            step: Step::Starting,
            asked: None,
        });
        let link = self
            .core
            .read(cx)
            .rex()
            .call("server.pairing.open", json!({}));
        cx.spawn(async move |this, cx| {
            let answer = link.await;
            let step = match &answer {
                Ok(answer) => match answer["link"].as_str() {
                    Some(link) => Step::Shows(Link {
                        text: link.to_owned(),
                        code: QrCode::new(link),
                    }),
                    None => Step::Failed("The server gave no code.".into()),
                },
                Err(error) => Step::Failed(error.to_string()),
            };
            // It fails when the window has closed.
            let _ = this.update(cx, |this, cx| {
                match &mut this.sheet {
                    Some(sheet) => sheet.step = step,
                    // The user did not wait for it.
                    None => this.call("server.pairing.close", json!({}), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The code is worth nothing from then on.
    pub(super) fn stop_pairing(&mut self, cx: &mut Context<Self>) {
        let sheet = self.sheet.take();
        if sheet.is_some_and(|sheet| matches!(sheet.step, Step::Shows(_))) {
            self.call("server.pairing.close", json!({}), cx);
        }
        cx.notify();
    }

    fn answer_device(&mut self, accepts: bool, cx: &mut Context<Self>) {
        let pairing = self.status.pairing.as_mut();
        let Some(request) = pairing.and_then(|pairing| pairing.request.take()) else {
            return;
        };
        let device = json!({"device_id": request.device_id});
        if accepts {
            self.call("server.pairing.confirm", device, cx);
            if let Some(sheet) = &mut self.sheet {
                sheet.step = Step::Paired(device_name(&request.name));
            }
        } else {
            self.call("server.pairing.reject", device, cx);
        }
        cx.notify();
    }

    /// Notes when a device asks.
    pub(super) fn follow_request(&mut self) {
        let pairing = self.status.pairing.as_ref();
        let id = pairing.and_then(|pairing| Some(&pairing.request.as_ref()?.device_id));
        if let Some(sheet) = &mut self.sheet {
            let known = sheet.asked.as_ref().map(|(id, _)| id);
            if known != id {
                sheet.asked = id.map(|id| (id.clone(), Instant::now()));
            }
        }
    }

    pub(super) fn pairing_sheet(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.sheet.as_ref()?;
        let this = cx.weak_entity();
        let act = move |act: fn(&mut Self, &mut Context<Self>)| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut gpui::App| {
                // It fails when the window has closed.
                let _ = this.update(cx, |this, cx| {
                    act(this, cx);
                    if this.sheet.is_none() {
                        this.give_focus_back(window, cx);
                    }
                });
            }
        };
        let quiet = Theme::get(cx).surfaces.text_secondary;
        let text = |text: String| div().text_center().text_color(quiet).child(text);
        let body = div().flex().flex_col().items_center().gap(px(12.));
        let pairing = self.status.pairing.as_ref();
        let request = pairing.and_then(|pairing| pairing.request.as_ref());
        let sheet = match (&open.step, request) {
            (Step::Shows(_), Some(request)) => {
                let name = device_name(&request.name);
                let code = div()
                    .text_role(TextRole::Title)
                    .child(readable(&request.code));
                let asked = open.asked.as_ref();
                let is_read = asked.is_some_and(|(_, since)| since.elapsed() >= TIME_TO_READ);
                sheet(format!("Pair {name}?"), &open.focus)
                    .ready(is_read)
                    .on_cancel(act(|this, cx| this.answer_device(false, cx)))
                    .main("Pair", act(|this, cx| this.answer_device(true, cx)))
                    .child(body.child(code).child(text(
                        "Only if the device in your hand shows the same digits.".into(),
                    )))
            }
            (Step::Shows(link), None) => {
                let copied = link.text.clone();
                let copy = button("copy-pairing", "Copy Link", PillKind::Quiet).on_click(
                    move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                    },
                );
                let error = pairing.and_then(|pairing| pairing.error.clone());
                let is_over = pairing.is_some_and(|pairing| pairing.open_until.is_none());
                let about = match (error, is_over) {
                    (Some(error), _) => error,
                    (None, true) => "This code has ended. Close this and pair again.".into(),
                    (None, false) => {
                        "Read it with Rex on the other device. It works for a few minutes.".into()
                    }
                };
                let code = link.code.as_ref().filter(|_| !is_over);
                sheet("Pair a Device", &open.focus)
                    .done(act(Self::stop_pairing))
                    .child(
                        body.children(code.map(|code| code.view(CODE)))
                            .child(text(about))
                            .child(copy),
                    )
            }
            (Step::Starting, _) => sheet("Pair a Device", &open.focus)
                .done(act(Self::stop_pairing))
                .child(body.child(text("Getting a code. It can take half a minute.".into()))),
            (Step::Failed(why), _) => sheet("Pair a Device", &open.focus)
                .done(act(Self::stop_pairing))
                .child(body.child(text(why.clone()))),
            (Step::Paired(name), _) => sheet("Device Paired", &open.focus)
                .done(act(Self::stop_pairing))
                .child(body.child(text(format!("{name} can now reach this server.")))),
        };
        Some(sheet.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_digits_are_easy_to_compare() {
        assert_eq!(readable("482913"), "482 913");
        assert_eq!(readable("48291"), "48291");
        assert_eq!(readable("é8291"), "é8291");
    }
}
