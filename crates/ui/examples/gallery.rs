//! Every shared piece on one page, to compare with the references.
//!
//! `gallery light` or `gallery dark` picks the colors, the system does otherwise.

use dinorex_ui::*;
use gpui::{
    App, Bounds, Context, Div, IntoElement, ParentElement, Render, Styled, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, red, rgb, size,
};

struct Gallery;

fn section(title: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_role(TextRole::Heading).child(title))
}

fn row() -> Div {
    div().flex().items_center().gap(px(12.))
}

fn buttons() -> Div {
    let toolbar = row()
        .child(icon_button("rest", Icon::Command))
        .child(icon_button("active", Icon::ActivityOpen).active(true))
        .child(icon_button("disabled", Icon::Plus).disabled(true));
    let header = row()
        .child(icon_button("split", Icon::SplitRight).pane_header())
        .child(icon_button("down", Icon::SplitDown).pane_header())
        .child(icon_button("float", Icon::Float).pane_header())
        .child(icon_button("zoom", Icon::Zoom).pane_header())
        .child(icon_button("close", Icon::Close).pane_header());
    section("Buttons").child(toolbar).child(header)
}

fn icons(cx: &App) -> Div {
    let color = Theme::get(cx).palette.content;
    let icons = Icon::ALL
        .iter()
        .map(|icon| icon.view(px(16.)).text_color(color));
    section("Icons").child(row().flex_wrap().children(icons))
}

fn tiles(cx: &App) -> Div {
    let colors = [0x3b71a3, 0xb0683a, 0x3f8f4a, 0x7a55d8, 0x33363b];
    let tiles = Glyph::ALL.iter().zip(colors.into_iter().cycle());
    let tiles =
        tiles.map(|(glyph, color)| tile_deck(&[Tile::new(*glyph, color)], px(16.), None, cx));
    section("Program tiles").child(row().flex_wrap().children(tiles))
}

fn popups(window: &Window, cx: &App) -> Div {
    let theme = Theme::get(cx);
    let selected = div()
        .mx(px(5.))
        .px(px(10.))
        .h(px(28.))
        .flex()
        .items_center()
        .justify_between()
        .rounded(px(10.))
        .bg(theme.surfaces.selection)
        .text_color(theme.surfaces.on_selection)
        .child("Selected row")
        .child(div().text_role(TextRole::Shortcut).child("Ctrl+K"));
    let other = div()
        .px(px(15.))
        .h(px(28.))
        .flex()
        .items_center()
        .child("Another row");
    let footer = div()
        .mt(px(5.))
        .h(px(35.))
        .px(px(15.))
        .flex()
        .items_center()
        .justify_end()
        .gap(px(7.))
        .border_t_1()
        .border_color(theme.surfaces.popup_divider)
        .text_role(TextRole::Caption)
        .text_color(theme.palette.content_secondary)
        .child("Action")
        .child(keycap("Enter", cx));
    let palette = popup(Elevation::Palette, window, cx)
        .w(px(330.))
        .pt(px(5.))
        .child(selected)
        .child(other)
        .child(footer);
    section("Popup").child(palette)
}

fn fading(cx: &App) -> Div {
    let title = "A long title that fades out over its last 20 points";
    let field = Theme::get(cx).surfaces.popup_field;
    section("Fading text")
        .child(div().w(px(160.)).bg(field).child(fading_text(title)))
        .child(div().w(px(160.)).bg(field).child(fading_text("Fits")))
}

/// A square child in a rounded parent: no red may show outside the corners.
fn clipped() -> Div {
    let card = || div().size(px(90.)).rounded(px(24.)).overflow_hidden();
    let bordered = card()
        .border_4()
        .border_color(rgb(0x3485fa))
        .child(div().size_full().bg(red()));
    let nested = card().child(
        div()
            .size(px(60.))
            .rounded(px(24.))
            .overflow_hidden()
            .child(div().size_full().bg(red()).child("Text at the corner")),
    );
    section("Rounded clip").child(
        row()
            .child(card().child(div().size_full().bg(red())))
            .child(bordered)
            .child(nested),
    )
}

fn scales(window: &Window, cx: &App) -> Div {
    let card = || {
        popup(Elevation::Popup, window, cx)
            .size(px(90.))
            .p(px(10.))
            .child("Card")
            .child(Icon::Zoom.view(px(16.)).text_color(red()))
            .child(div().mt(px(20.)).mx(px(-10.)).h(px(30.)).bg(red()))
    };
    section("Scale and opacity").child(
        row()
            .child(scaled(card(), 1., 1.))
            .child(scaled(card(), 0.75, 0.8))
            .child(scaled(card(), 0.5, 0.6).around(0.5, 0.)),
    )
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        div()
            .size_full()
            .flex()
            .gap(px(40.))
            .p(px(24.))
            .bg(theme.surfaces.window)
            .text_color(theme.palette.content)
            .text_role(TextRole::Row)
            .child(
                div()
                    .w(px(340.))
                    .flex()
                    .flex_col()
                    .gap(px(24.))
                    .child(buttons())
                    .child(icons(cx))
                    .child(tiles(cx))
                    .child(popups(window, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(24.))
                    .child(fading(cx))
                    .child(clipped())
                    .child(scales(window, cx))
                    .child(section("Tooltip").child(
                        cx.new(|_| Tooltip::new("New Tab").shortcut(Some("Ctrl+Shift+T".into()))),
                    )),
            )
    }
}

fn main() {
    let color_scheme = match std::env::args().nth(1).as_deref() {
        Some("light") => ColorScheme::Light,
        Some("dark") => ColorScheme::Dark,
        _ => ColorScheme::Auto,
    };
    let app = gpui_platform::application().with_assets(Assets);
    app.run(move |cx| {
        let settings = Settings {
            color_scheme,
            ..Default::default()
        };
        init(settings, cx);
        let bounds = Bounds::centered(None, size(px(780.), px(560.)), cx);
        let options = WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("dinorex-gallery".into()),
            ..Default::default()
        };
        cx.open_window(options, |_, cx| cx.new(|_| Gallery))
            .expect("gallery window");
    });
}
