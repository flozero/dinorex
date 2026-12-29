//! The Tailscale that is in the Rex server: signing in, and who can come through it.

use super::Access;
use dinorex_ui::controls::{button, card, card_section, setting_row, sheet, switch, text_box};
use dinorex_ui::{PillKind, TextRole, Theme, Typography};
use gpui::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, FocusHandle, Focusable, IntoElement,
    ParentElement, Pixels, SharedString, Styled, Window, div, px,
};
use gpui_base::input::{InputEvent, InputState};
use serde::Deserialize;
use serde_json::{Value, json};

const FIELD: Pixels = px(220.);

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Tailscale {
    /// `disabled`, `starting`, `needs_login`, `needs_machine_approval` or `running`.
    state: String,
    error: Option<String>,
    dns_name: Option<String>,
    auth_url: Option<String>,
    account: Option<Account>,
    allow_tailnet_members: bool,
    tags: Option<Vec<String>>,
    https: Option<Https>,
    control_url: Option<String>,
    outbound: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Account {
    login_name: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Https {
    url: Option<String>,
}

/// The sheet with what only the start of a sign-in can choose.
pub struct SignIn {
    hostname: Entity<InputState>,
    tags: Entity<InputState>,
    control_url: Entity<InputState>,
    focus: FocusHandle,
}

impl Tailscale {
    fn is_on(&self) -> bool {
        self.state != "disabled"
    }

    fn title(&self) -> &'static str {
        match self.state.as_str() {
            "disabled" => "Tailscale is off",
            "needs_login" => "Sign in to Tailscale",
            "needs_machine_approval" => "Waiting for an administrator of the tailnet",
            "running" => "Signed in to Tailscale",
            _ => "Starting Tailscale…",
        }
    }

    fn about(&self) -> String {
        match (&self.error, &self.account) {
            (Some(error), _) => error.clone(),
            (None, Some(account)) if self.is_on() => format!("Signed in as {}", account.login_name),
            _ if self.is_on() => String::new(),
            _ => "It lets your other devices reach this server, wherever they are.".into(),
        }
    }

    /// What each start has to say again, or the server goes back to its defaults.
    fn enable(&self) -> Value {
        json!({
            "allow_tailnet_members": self.allow_tailnet_members,
            "outbound": self.outbound,
        })
    }

    /// The page of the browser where the user signs in.
    fn sign_in_page(&self) -> Option<&str> {
        let url = self.auth_url.as_deref()?;
        let is_page = url.starts_with("https://") || url.starts_with("http://");
        is_page.then_some(url)
    }
}

/// As Tailscale takes them.
fn is_hostname(name: &str) -> bool {
    let is_known = |letter: char| letter.is_ascii_alphanumeric() || letter == '-';
    (1..=63).contains(&name.len())
        && name.chars().all(is_known)
        && !name.starts_with('-')
        && !name.ends_with('-')
}

/// `tag:rex, server` gives `tag:rex` and `tag:server`.
fn read_tags(text: &str) -> Vec<String> {
    let tags = text.split([',', ' ']).filter(|tag| !tag.is_empty());
    let named = tags.map(|tag| format!("tag:{}", tag.trim_start_matches("tag:")));
    named.collect()
}

/// What is wrong in the sheet.
fn problem(hostname: &str, control_url: &str) -> Option<&'static str> {
    if !hostname.is_empty() && !is_hostname(hostname) {
        return Some(
            "The name has 1 to 63 letters, digits and hyphens, and no hyphen at its ends.",
        );
    }
    let is_page = control_url.starts_with("https://") || control_url.starts_with("http://");
    (!control_url.is_empty() && !is_page)
        .then_some("The address of a control server starts with https://.")
}

impl Access {
    pub(super) fn tailscale_card(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tailscale = self.status.tailscale.clone()?;
        let is_on = tailscale.is_on();
        let state = setting_row(tailscale.title())
            .about(tailscale.about())
            .control(div().children(self.state_button(&tailscale, cx)));
        let args = tailscale.enable();
        let serve = switch("tailscale-serve", is_on)
            .name("Serve over Tailscale")
            .on_change(cx.processor(move |this, on: bool, _, cx| match on {
                true => this.call("server.tailscale.enable", args.clone(), cx),
                false => this.call("server.tailscale.disable", json!({}), cx),
            }));
        let serve = setting_row("Serve over Tailscale")
            .about("The devices of your tailnet can reach this server.")
            .control(serve);
        let mut rows = card().child(state).child(serve);
        if is_on {
            let args = tailscale.enable();
            let limit = switch("tailscale-limit", !tailscale.allow_tailnet_members)
                .name("Limit access to your Tailscale account")
                .on_change(cx.processor(move |this, on: bool, _, cx| {
                    let mut args = args.clone();
                    args["allow_tailnet_members"] = (!on).into();
                    this.call("server.tailscale.enable", args, cx);
                }));
            rows = rows.child(
                setting_row("Limit access to your Tailscale account")
                    .about("Else the rules of the tailnet say who can come.")
                    .control(limit),
            );
            rows = rows.child(self.address_row(&tailscale, cx));
            rows = rows.child(self.hostname_row(&tailscale, window, cx));
        }
        let quiet = Theme::get(cx).surfaces.text_secondary;
        let value = |title: &'static str, value: String| {
            let value = div().max_w(px(300.)).truncate().child(value);
            setting_row(title).control(value.text_role(TextRole::Row).text_color(quiet))
        };
        let tags = tailscale.tags.filter(|tags| !tags.is_empty());
        rows = rows
            .children(tags.map(|tags| value("Tags", tags.join(", "))))
            .children(
                tailscale
                    .control_url
                    .map(|url| value("Control server", url)),
            );
        Some(card_section("Tailscale", rows).into_any_element())
    }

    fn state_button(&self, tailscale: &Tailscale, cx: &mut Context<Self>) -> Option<AnyElement> {
        let act = match tailscale.state.as_str() {
            "disabled" => button(
                "tailscale-options",
                "Sign In With Options…",
                PillKind::Quiet,
            )
            .on_click(cx.listener(|this, _, window, cx| this.open_sign_in(window, cx))),
            "needs_login" => {
                let page = tailscale.sign_in_page().map(str::to_owned);
                button("tailscale-login", "Sign In", PillKind::Main).on_click(cx.listener(
                    move |this, _, _, cx| match &page {
                        Some(page) => cx.open_url(page),
                        // The link comes with one of the next answers.
                        None => this.call("server.tailscale.login", json!({}), cx),
                    },
                ))
            }
            "running" => button("tailscale-logout", "Sign Out…", PillKind::Quiet).on_click(
                cx.listener(|this, _, window, cx| {
                    this.ask(
                        "Sign out of Tailscale?",
                        "The devices that came through it are disconnected. Sessions go on.",
                        "Sign Out",
                        |this, cx| this.call("server.tailscale.logout", json!({}), cx),
                        window,
                        cx,
                    )
                }),
            ),
            _ => return None,
        };
        Some(act.into_any_element())
    }

    fn address_row(
        &self,
        tailscale: &Tailscale,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let url = tailscale.https.as_ref().and_then(|https| https.url.clone());
        let about = match (&url, tailscale.state.as_str()) {
            (Some(url), _) => url.clone(),
            (None, "running") => "Waiting for an HTTPS certificate…".into(),
            _ => "It comes once you are signed in.".into(),
        };
        let copy = url.map(|url| {
            button("tailscale-copy", "Copy", PillKind::Quiet).on_click(cx.listener(
                move |_, _, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(url.clone())),
            ))
        });
        setting_row("Remote address")
            .about(about)
            .control(div().children(copy))
    }

    fn hostname_row(
        &mut self,
        tailscale: &Tailscale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let now = tailscale.dns_name.as_deref().unwrap_or_default();
        let now: SharedString = now.split('.').next().unwrap_or_default().to_owned().into();
        let field = self.hostname.get_or_insert_with(|| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder("rex"));
            cx.subscribe(&field, |this, field, event, cx| {
                let name = field.read(cx).value().trim().to_owned();
                if matches!(event, InputEvent::PressEnter { .. }) && is_hostname(&name) {
                    this.call("server.tailscale.rename", json!({"hostname": name}), cx);
                }
                cx.notify();
            })
            .detach();
            field
        });
        let field = field.clone();
        // The name of the server, until the user writes there.
        let is_free = !field.focus_handle(cx).is_focused(window);
        if is_free && field.read(cx).value() != now {
            field.update(cx, |field, cx| field.set_value(now, window, cx));
        }
        let name = field.read(cx).value();
        let about = match is_free || is_hostname(name.trim()) {
            true => "The start of the address.",
            false => "1 to 63 letters, digits and hyphens, and no hyphen at its ends.",
        };
        setting_row("Preferred hostname")
            .about(about)
            .control(text_box(&field, FIELD, window, cx))
    }

    fn open_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut field = |hint: &'static str| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        };
        let sheet = SignIn {
            hostname: field("rex"),
            tags: field("tag:server"),
            control_url: field("https://headscale.example"),
            focus: cx.focus_handle(),
        };
        sheet.hostname.focus_handle(cx).focus(window, cx);
        self.sign_in = Some(sheet);
        cx.notify();
    }

    fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.sign_in.take() else {
            return;
        };
        let text = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let (hostname, control_url) = (text(&sheet.hostname), text(&sheet.control_url));
        let tags = read_tags(&text(&sheet.tags));
        let mut args = self.status.tailscale.clone().unwrap_or_default().enable();
        if !hostname.is_empty() {
            args["hostname"] = hostname.into();
        }
        if !control_url.is_empty() {
            args["control_url"] = control_url.into();
        }
        if !tags.is_empty() {
            // A device with tags has no owner, so the rules of the tailnet decide.
            args["allow_tailnet_members"] = true.into();
            args["advertise_tags"] = tags.into();
        }
        self.call("server.tailscale.enable", args, cx);
        self.give_focus_back(window, cx);
    }

    pub(super) fn sign_in_sheet(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.sign_in.as_ref()?;
        let text = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let problem = problem(&text(&open.hostname), &text(&open.control_url));
        let bad = Theme::get(cx).palette.danger;
        let (hostname, tags) = (open.hostname.clone(), open.tags.clone());
        let control_url = open.control_url.clone();
        let rows = card()
            .child(setting_row("Hostname").control(text_box(&hostname, FIELD, window, cx)))
            .child(
                setting_row("Tags")
                    .about("With tags, the whole tailnet can come.")
                    .control(text_box(&tags, FIELD, window, cx)),
            )
            .child(
                setting_row("Control server")
                    .about("Empty: the one of Tailscale.")
                    .control(text_box(&control_url, FIELD, window, cx)),
            );
        let problem = div()
            .min_h(px(16.))
            .px(px(10.))
            .text_role(TextRole::Caption)
            .text_color(bad)
            .children(problem);
        let is_ready = self.sign_in_is_ready(cx);
        let (cancels, signs_in) = (cx.weak_entity(), cx.weak_entity());
        let sheet = sheet("Sign In to Tailscale", &open.focus)
            .ready(is_ready)
            .on_cancel(move |window, cx| {
                // It fails when the window has closed.
                let _ = cancels.update(cx, |this, cx| {
                    this.sign_in = None;
                    this.give_focus_back(window, cx);
                    cx.notify();
                });
            })
            .main("Continue", move |window, cx| {
                let _ = signs_in.update(cx, |this, cx| this.sign_in(window, cx));
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(rows)
                    .child(problem),
            );
        Some(sheet.into_any_element())
    }

    fn sign_in_is_ready(&self, cx: &Context<Self>) -> bool {
        self.sign_in.as_ref().is_some_and(|sheet| {
            let hostname = sheet.hostname.read(cx).value();
            problem(hostname.trim(), sheet.control_url.read(cx).value().trim()).is_none()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_and_the_address_are_checked_before() {
        assert!(is_hostname("studio-2"));
        for name in ["", "-a", "a-", "a.b", "é", &"a".repeat(64)] {
            assert!(!is_hostname(name), "{name}");
        }
        assert_eq!(problem("", ""), None);
        assert_eq!(problem("rex", "https://headscale.example"), None);
        assert!(problem("a b", "").is_some());
        assert!(problem("", "headscale.example").is_some());
    }

    #[test]
    fn a_tag_has_its_prefix_once() {
        assert_eq!(read_tags("tag:rex, server"), ["tag:rex", "tag:server"]);
        assert_eq!(read_tags(" , "), [""; 0]);
    }

    #[test]
    fn a_change_keeps_what_was_chosen() {
        let status = json!({"state": "running", "allow_tailnet_members": true, "outbound": true});
        let status: Tailscale = serde_json::from_value(status).unwrap();
        let wanted = json!({"allow_tailnet_members": true, "outbound": true});
        assert_eq!(status.enable(), wanted);
    }

    #[test]
    fn only_a_page_opens() {
        let with = |url: &str| Tailscale {
            auth_url: Some(url.into()),
            ..Tailscale::default()
        };
        assert!(with("https://login.example/a").sign_in_page().is_some());
        assert!(with("file:///etc/passwd").sign_in_page().is_none());
    }
}
