//! Proof of the stack: a borderless window, rounded panes, one spring and a ghostty grid.
//!
//! STACK_LAYER=1 also opens a drop-down window through layer-shell.

mod grid;

use dinorex_term::Screen;
use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{
    AnimationExt, App, Bounds, BoxShadow, Context, Corners, Decorations, FontWeight, MouseButton,
    Pixels, Point, ResizeEdge, Size, SpringAnimation, SpringConfig, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind, WindowOptions, div,
    hsla, prelude::*, px, rgb, rgba, size,
};
use std::time::Duration;

const VT: &str = concat!(
    "\x1b[1;32m~/dev/dinorex\x1b[0m \x1b[34mmain\x1b[0m $ ls\r\n",
    "\x1b[1mbold\x1b[0m \x1b[3mitalic\x1b[0m \x1b[4munderline\x1b[0m \x1b[9mstrike\x1b[0m \x1b[7m inverse \x1b[0m\r\n",
    "\x1b[41m 1 \x1b[42m 2 \x1b[43m 3 \x1b[44m 4 \x1b[45m 5 \x1b[46m 6 \x1b[0m \x1b[38;2;255;140;80mtrue color\x1b[0m\r\n",
    "ligatures: -> => != === |> fi\r\n",
    "wide: 日本語 한국어 | emoji: 🦖 👩‍💻 🇫🇷 |\r\n",
    "╭──────────┬──────────╮\r\n│ box      │ drawing  │\r\n╰──────────┴──────────╯\r\n",
    "▁▂▃▄▅▆▇█ ░▒▓ \u{e0b0} \u{f121} \u{f09b}\r\n",
    "$ ",
);

struct Root {
    open: bool,
}

impl Root {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(1200))
                    .await;
                let toggled = this.update(cx, |this, cx| {
                    this.open = !this.open;
                    cx.notify();
                });
                if toggled.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self { open: false }
    }
}

fn pane() -> gpui::Div {
    div()
        .flex_1()
        .h_full()
        .rounded(px(12.))
        .bg(rgb(0x1c1d22))
        .border_1()
        .border_color(rgba(0xffffff14))
        .p(px(14.))
}

fn resize_edge(at: Point<Pixels>, size: Size<Pixels>, inset: Pixels) -> Option<ResizeEdge> {
    let (left, right) = (at.x < inset, at.x > size.width - inset);
    let (top, bottom) = (at.y < inset, at.y > size.height - inset);
    Some(match (top, bottom, left, right) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Top,
        (_, true, ..) => ResizeEdge::Bottom,
        (_, _, true, _) => ResizeEdge::Left,
        (.., true) => ResizeEdge::Right,
        _ => return None,
    })
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let tiled = match window.window_decorations() {
            Decorations::Client { tiling } => tiling.is_tiled(),
            Decorations::Server => true,
        };
        let (inset, radius) = if tiled {
            (px(0.), px(0.))
        } else {
            (px(12.), px(16.))
        };
        window.set_client_inset(inset);
        window.set_client_corner_radii(Corners::all(radius));

        let sidebar = div()
            .w(px(190.))
            .h_full()
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(["dinorex", "kobo-os", "kata"].into_iter().enumerate().map(
                |(index, name)| {
                    div()
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .when(index == 0, |row| row.bg(rgba(0xffffff18)))
                        .child(name)
                },
            ));
        let spring = div()
            .h(px(28.))
            .rounded(px(14.))
            .bg(rgb(0x6d8cff))
            .with_spring(
                "pill",
                SpringAnimation::new(SpringConfig::new(170., 14., 1.)).to(if self.open {
                    px(260.)
                } else {
                    px(60.)
                }),
                |pill, width| pill.w(width),
            );

        div().size_full().p(inset).child(
            div()
                .size_full()
                .flex()
                .gap(px(8.))
                .p(px(8.))
                .rounded(radius)
                .bg(rgba(0x0e0f12d8))
                .when(!tiled, |root| {
                    root.border_1().border_color(rgba(0xffffff20)).shadow(vec![
                        BoxShadow::new(px(0.), px(3.), hsla(0., 0., 0., 0.5)).blur_radius(px(6.)),
                    ])
                })
                .font_family("Liberation Sans")
                .text_size(px(13.))
                .text_color(rgb(0xd7d9e0))
                .on_mouse_down(
                    MouseButton::Left,
                    move |event, window, _| match resize_edge(
                        event.position,
                        window.viewport_size(),
                        inset + px(6.),
                    ) {
                        Some(edge) => window.start_window_resize(edge),
                        None => window.start_window_move(),
                    },
                )
                .child(sidebar)
                .child(pane().child(grid::grid(VT, 46, 14)))
                .child(
                    pane()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .child("Second pane"),
                        )
                        .child("Spring animation, retargeted every 1.2 s")
                        .child(spring)
                        .child(gpui_base::Button::new("button").child("gpui-base button")),
                ),
        )
    }
}

struct DropDown;

impl Render for DropDown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(14.))
            .rounded_b(px(16.))
            .bg(rgba(0x0e0f12f0))
            .child(grid::grid(
                "\x1b[35mdrop-down\x1b[0m through layer-shell\r\n$ ",
                46,
                4,
            ))
    }
}

fn main() {
    let mut screen = Screen::new(10, 2).expect("libghostty-vt");
    println!(
        "ghostty cells: {} rows",
        screen.frame().expect("render state").lines.len()
    );
    gpui_platform::application().run(|cx: &mut App| {
        gpui_base::init(cx);
        cx.open_window(
            WindowOptions {
                titlebar: None,
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(1100.), px(420.)),
                })),
                app_id: Some("dinorex".into()),
                window_background: WindowBackgroundAppearance::Blurred,
                window_decorations: Some(WindowDecorations::Client),
                ..Default::default()
            },
            |_, cx| cx.new(Root::new),
        )
        .expect("main window");

        if std::env::var_os("STACK_LAYER").is_some() {
            cx.open_window(
                WindowOptions {
                    titlebar: None,
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(600.), px(130.)),
                    })),
                    app_id: Some("dinorex-dropdown".into()),
                    window_background: WindowBackgroundAppearance::Transparent,
                    kind: WindowKind::LayerShell(LayerShellOptions {
                        namespace: "dinorex-dropdown".into(),
                        layer: Layer::Top,
                        anchor: Anchor::TOP,
                        keyboard_interactivity: KeyboardInteractivity::OnDemand,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |_, cx| cx.new(|_| DropDown),
            )
            .expect("layer-shell window");
        }
    });
}
