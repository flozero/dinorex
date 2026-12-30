//! The pages of the onboarding.

use super::pairs;
use super::{SCHEMES, Step, Welcome};
use crate::actions::{shortcut, why_not};
use crate::agents;
use dinorex_ui::controls::{button, card as card_of_rows, setting_row};
use dinorex_ui::{
    ColorScheme, Icon, PillKind, Settings, TextRole, Theme, ToolbarPlacement, Typography,
    pill_button, update_settings,
};
use gpui::{
    AnyElement, App, Context, Div, Hsla, MouseButton, Pixels, SharedString, Stateful, Window,
    WindowAppearance, div, prelude::*, px, relative,
};

const WIDTH: Pixels = px(440.);
const DOT: Pixels = px(6.);
/// The small drawing of a window.
const DRAWING: (Pixels, Pixels) = (px(84.), px(54.));

/// The keys that help most on the first day.
const KEYS: [(&str, &str); 7] = [
    ("client.palette.toggle", "Find any command"),
    ("client.tab.new", "Open a tab"),
    ("pane.split.right", "Split the pane"),
    ("pane.go_to", "Go to any tab or pane"),
    ("client.quick_look", "Preview the files on screen"),
    ("pane.copy_mode.enter", "Move in the text with the keys"),
    ("client.key_hints.show", "See the other shortcuts"),
];

impl Welcome {
    fn page(&self, cx: &mut Context<Self>) -> (&'static str, &'static str, AnyElement) {
        match self.step {
            Step::Hello => (
                "Welcome to dinorex",
                "Your terminals live in the Rex server, not in this window.",
                hello(cx).into_any_element(),
            ),
            Step::Look => (
                "Choose How It Looks",
                "Everything changes at once. You can come back to it later.",
                self.look(cx).into_any_element(),
            ),
            Step::Agents => (
                "Coding Agents",
                "They can learn to use Rex. You choose which ones, now or in the settings.",
                card_of_rows()
                    .children(agents::list(None, cx))
                    .into_any_element(),
            ),
            Step::Keys => (
                "A Few Useful Keys",
                "Any of them can be changed from the command palette.",
                self.keys(cx).into_any_element(),
            ),
        }
    }

    fn look(&self, cx: &mut Context<Self>) -> Div {
        let settings = Settings::get(cx);
        let (scheme, placement) = (settings.color_scheme, settings.toolbar_placement);
        let row = || div().flex().justify_center().gap(px(10.));
        let schemes = SCHEMES.map(|choice| {
            let name = match choice {
                ColorScheme::Auto => "System",
                ColorScheme::Light => "Light",
                ColorScheme::Dark => "Dark",
            };
            card(name, choice == scheme, scheme_drawing(choice, cx), cx).on_click(
                move |_, _, cx| update_settings(cx, |settings| settings.color_scheme = choice),
            )
        });
        let places = [
            ("Above", ToolbarPlacement::Above),
            ("Below", ToolbarPlacement::Below),
            ("Left", ToolbarPlacement::Left),
            ("Right", ToolbarPlacement::Right),
        ];
        let places = places.map(|(name, choice)| {
            card(name, choice == placement, tabs_drawing(choice, cx), cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.workspace
                        .update(cx, |workspace, cx| workspace.place_tabs(choice, cx))
                },
            ))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(heading("Colors", cx))
            .child(row().children(schemes))
            .child(heading("Themes", cx).mt(px(8.)))
            .child(pairs::grid(cx))
            .child(heading("Tabs", cx).mt(px(8.)))
            .child(row().children(places))
    }

    /// Then the phone, which needs no account.
    fn keys(&self, cx: &mut Context<Self>) -> Div {
        let workspace = self.workspace.read(cx);
        let can_pair = why_not(&"client.pair_device".into(), workspace, cx).is_none();
        let phone = can_pair.then(|| {
            let pair = button("pair", "Pair…", PillKind::Quiet).on_click(cx.listener(
                |this, _, window, cx| {
                    this.workspace
                        .update(cx, |workspace, cx| workspace.pair_device(window, cx))
                },
            ));
            let row = setting_row("Use it from a phone")
                .about("The phone reads a code. It works without Tailscale.")
                .control(pair);
            div().mt(px(8.)).child(card_of_rows().child(row))
        });
        keys(cx).children(phone)
    }

    fn steps(&self, cx: &App) -> Div {
        let palette = &Theme::get(cx).palette;
        let dots = Step::ALL.map(|step| {
            let color = match step == self.step {
                true => palette.accent_solid,
                false => palette.content_tertiary.opacity(0.5),
            };
            div().size(DOT).rounded(DOT / 2.).bg(color)
        });
        div().flex().items_center().gap(DOT).children(dots)
    }

    fn buttons(&self, cx: &mut Context<Self>) -> Div {
        let previous = self.step.previous().map(|step| {
            pill_button("back", "Back", PillKind::Quiet, cx)
                .on_click(cx.listener(move |this, _, _, cx| this.go_to(Some(step), cx)))
        });
        let next = match self.step.next() {
            Some(_) => "Continue",
            None => "Start",
        };
        let next = pill_button("next", next, PillKind::Main, cx)
            .on_click(cx.listener(|this, _, window, cx| this.next(window, cx)));
        div()
            .flex()
            .items_center()
            .w_full()
            .child(self.steps(cx))
            .child(div().flex_1())
            .child(div().flex().gap(px(8.)).children(previous).child(next))
    }
}

fn heading(text: &'static str, cx: &App) -> Div {
    div()
        .text_role(TextRole::Heading)
        .text_color(Theme::get(cx).palette.content_secondary)
        .text_center()
        .child(text)
}

fn hello(cx: &App) -> Div {
    let palette = &Theme::get(cx).palette;
    let lines = [
        (
            Icon::Session,
            "Close the window, and your programs keep running.",
        ),
        (
            Icon::SplitRight,
            "Put terminals, files and other blocks side by side in a tab.",
        ),
        (
            Icon::Command,
            "The command palette finds every command, session and tab.",
        ),
    ];
    let lines = lines.map(|(icon, text)| {
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(icon.view(px(18.)).text_color(palette.accent_solid))
            .child(div().min_w_0().text_role(TextRole::Row).child(text))
    });
    div().flex().flex_col().gap(px(14.)).children(lines)
}

fn keys(cx: &App) -> Div {
    let palette = &Theme::get(cx).palette;
    let line = |keys: SharedString, text: &'static str| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .text_role(TextRole::Row)
            .child(text)
            .child(
                div()
                    .flex_none()
                    .px(px(7.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .bg(palette.content_secondary.opacity(0.12))
                    .text_role(TextRole::Shortcut)
                    .child(keys),
            )
    };
    // One that the user has removed has nothing to say.
    let lines = KEYS
        .iter()
        .filter_map(|(action, text)| Some(line(shortcut(*action, cx)?, text)));
    div().flex().flex_col().gap(px(9.)).children(lines)
}

/// A choice, with a drawing of what it does.
fn card(name: &'static str, chosen: bool, drawing: Div, cx: &App) -> Stateful<Div> {
    let palette = &Theme::get(cx).palette;
    let (border, text) = match chosen {
        true => (palette.accent_solid, palette.content),
        false => (
            palette.content_tertiary.opacity(0.4),
            palette.content_secondary,
        ),
    };
    div()
        .id(name)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(5.))
        .cursor_pointer()
        .child(
            div()
                .p(px(2.))
                .rounded(px(9.))
                .border_1()
                .border_color(border)
                .child(drawing),
        )
        .child(
            div()
                .text_role(TextRole::Caption)
                .text_color(text)
                .child(name),
        )
}

fn drawing(color: Hsla) -> Div {
    let (width, height) = DRAWING;
    div()
        .relative()
        .w(width)
        .h(height)
        .rounded(px(6.))
        .overflow_hidden()
        .bg(color)
}

/// A few lines of text in a terminal of this theme.
fn terminal(theme: &Theme) -> Div {
    let line = |share: f32, color: Hsla| {
        let line = div().h(px(3.)).w(relative(share)).rounded(px(1.5));
        line.bg(color)
    };
    let palette = &theme.palette;
    div()
        .size_full()
        .p(px(8.))
        .flex()
        .flex_col()
        .gap(px(5.))
        .bg(theme.surfaces.pane)
        .child(line(0.35, palette.accent_solid))
        .child(line(0.8, palette.content_secondary))
        .child(line(0.6, palette.content_secondary))
}

fn scheme_drawing(scheme: ColorScheme, cx: &App) -> Div {
    let theme = |color_scheme| {
        let settings = Settings {
            color_scheme,
            ..Settings::get(cx).clone()
        };
        Theme::new(&settings, WindowAppearance::Light, cx.global())
    };
    let (light, dark) = (theme(ColorScheme::Light), theme(ColorScheme::Dark));
    let place = drawing(light.surfaces.pane).flex();
    let half = |theme| div().flex_1().h_full().child(terminal(theme));
    match scheme {
        ColorScheme::Light => place.child(terminal(&light)),
        ColorScheme::Dark => place.child(terminal(&dark)),
        ColorScheme::Auto => place.child(half(&light)).child(half(&dark)),
    }
}

fn tabs_drawing(placement: ToolbarPlacement, cx: &App) -> Div {
    let palette = &Theme::get(cx).palette;
    let is_sidebar = placement.is_sidebar();
    let tab = |color: Hsla| {
        let tab = div().rounded(px(2.)).bg(color);
        match is_sidebar {
            true => tab.w_full().h(px(5.)),
            false => tab.w(px(16.)).h(px(5.)),
        }
    };
    let tabs = div()
        .flex()
        .flex_none()
        .gap(px(3.))
        .p(px(4.))
        .when(is_sidebar, |tabs| tabs.flex_col().w(px(26.)))
        .child(tab(palette.accent_solid))
        .child(tab(palette.content_tertiary))
        .child(tab(palette.content_tertiary));
    let pane = div()
        .flex_1()
        .m(px(3.))
        .rounded(px(4.))
        .bg(palette.content_secondary.opacity(0.14));
    let place = drawing(palette.content_secondary.opacity(0.08)).flex();
    match placement {
        ToolbarPlacement::Above => place.flex_col().child(tabs).child(pane),
        ToolbarPlacement::Below => place.flex_col().child(pane).child(tabs),
        ToolbarPlacement::Left => place.child(tabs).child(pane),
        ToolbarPlacement::Right => place.child(pane).child(tabs),
    }
}

impl Render for Welcome {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, text, page) = self.page(cx);
        let palette = Theme::get(cx).palette.clone();
        let card = div()
            .flex()
            .flex_col()
            .w(WIDTH)
            .max_w_full()
            .gap(px(22.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().text_role(TextRole::Title).child(title))
                    .child(
                        div()
                            .text_role(TextRole::Row)
                            .text_color(palette.content_secondary)
                            .child(text),
                    ),
            )
            .child(page)
            .child(self.buttons(cx));
        div()
            .id("welcome")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.focus.focus(window, cx)),
            )
            .size_full()
            .overflow_y_scroll()
            .text_color(palette.content)
            .child(
                div()
                    .min_h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(24.))
                    .child(card),
            )
    }
}
