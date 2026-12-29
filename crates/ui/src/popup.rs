//! The surface of popups and windows: two hairlines and a soft shadow.

use crate::Theme;
use crate::theme::shade;
use gpui::{App, BoxShadow, Div, Pixels, Styled, Window, div, px, white};

/// How high a surface floats above the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    Tooltip,
    /// Menus, pickers and cards.
    Popup,
    /// The command palette.
    Palette,
    /// A floating pane, over the others.
    Pane,
    /// The same, minimized.
    Capsule,
    /// A window of the desktop that draws its own shadow.
    Window,
}

impl Elevation {
    pub fn radius(self) -> Pixels {
        match self {
            Self::Tooltip => px(6.),
            Self::Pane => px(10.),
            Self::Capsule => px(15.),
            Self::Popup | Self::Palette | Self::Window => px(16.),
        }
    }

    /// In dark mode the dark line outside and the light line inside both
    /// matter: with only one of them, the popup looks flat.
    pub fn shadows(self, dark: bool, hairline: Pixels) -> Vec<BoxShadow> {
        let outline = |alpha| BoxShadow::new(px(0.), px(0.), shade(alpha)).spread_radius(hairline);
        let inner_light = |alpha| {
            BoxShadow::new(px(0.), px(0.), white().opacity(alpha))
                .spread_radius(hairline)
                .inset()
        };
        match (self, dark) {
            (Self::Palette, false) => vec![outline(0.2), soft(10., 32., 0.2), soft(2., 8., 0.08)],
            (Self::Palette, true) => vec![
                outline(0.85),
                inner_light(0.2),
                soft(12., 36., 0.5),
                soft(2., 8., 0.25),
            ],
            (Self::Popup, false) => vec![outline(0.18), soft(8., 28., 0.18), soft(2., 6., 0.08)],
            (Self::Popup, true) => vec![outline(0.6), inner_light(0.12), soft(10., 30., 0.45)],
            (Self::Pane, false) => vec![outline(0.12), soft(10., 40., 0.22), soft(2., 8., 0.06)],
            (Self::Pane, true) => vec![outline(0.7), soft(12., 44., 0.55), soft(2., 8., 0.25)],
            (Self::Capsule, false) => vec![soft(3., 12., 0.18)],
            (Self::Capsule, true) => vec![outline(0.4), soft(3., 12., 0.4)],
            (Self::Window, false) => vec![outline(0.18), soft(4., 16., 0.22)],
            (Self::Window, true) => vec![outline(0.6), soft(4., 16., 0.4)],
            (Self::Tooltip, false) => vec![outline(0.18), soft(2., 6., 0.12)],
            (Self::Tooltip, true) => vec![outline(0.6), inner_light(0.12), soft(2., 8., 0.35)],
        }
    }
}

/// A shadow written as in CSS, where the blur is twice what GPUI expects.
fn soft(y: f32, css_blur: f32, alpha: f32) -> BoxShadow {
    BoxShadow::new(px(0.), px(y), shade(alpha)).blur_radius(px(css_blur / 2.))
}

/// The thinnest line the screen can draw: half a point at scale 2, one at scale 1.
pub fn hairline(window: &Window) -> Pixels {
    px(1. / window.scale_factor().clamp(1., 2.))
}

/// An empty popup. Its content is cut at the rounded corners.
pub fn popup(elevation: Elevation, window: &Window, cx: &App) -> Div {
    let theme = Theme::get(cx);
    div()
        .rounded(elevation.radius())
        .overflow_hidden()
        .bg(theme.surfaces.popup)
        .shadow(elevation.shadows(theme.dark, hairline(window)))
        .text_color(theme.surfaces.text)
}
