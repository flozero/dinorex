//! The small colored tiles that stand for programs, alone or fanned out like cards.

use crate::color::hex;
use crate::{Glyph, Settings, ShellIcon, Theme};
use gpui::{
    App, Div, Hsla, ParentElement, Pixels, SharedString, Styled, Transformation, black, div,
    prelude::*, px, radians, rgb, svg, white,
};

/// How a program looks on a tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    pub glyph: Glyph,
    /// `0xRRGGBB`, as programs choose their colors in both themes.
    pub fill: u32,
    pub ink: u32,
}

impl Tile {
    pub const SHELL: Self = Self::new(Glyph::Terminal, 0x24282e);

    /// A white glyph on a color.
    pub const fn new(glyph: Glyph, fill: u32) -> Self {
        Self {
            glyph,
            fill,
            ink: 0xffffff,
        }
    }

    pub const fn ink(mut self, ink: u32) -> Self {
        self.ink = ink;
        self
    }

    /// The same drawing in grey.
    pub fn grey(self, theme: &Theme) -> Self {
        Self {
            fill: hex(theme.palette.content_tertiary),
            ink: hex(theme.palette.surface),
            ..self
        }
    }

    /// A shell takes the colors that the user chose for it.
    fn chosen(self, settings: &Settings, theme: &Theme) -> Self {
        let (fill, ink) = match settings.shell_icon {
            _ if self != Self::SHELL => return self,
            ShellIcon::Own => return self,
            ShellIcon::Theme => (theme.terminal.background, theme.terminal.foreground),
            ShellIcon::Accent => (
                hex(theme.palette.accent_solid),
                hex(theme.palette.accent_on_solid),
            ),
        };
        Self { fill, ink, ..self }
    }
}

/// One drawing of a tile. They lie on each other, and each takes one color.
#[derive(Clone, Copy)]
pub(crate) enum Layer {
    /// The whole tile, seen only as its thin outline.
    Card,
    Face,
    /// Light that comes from above.
    Shine,
    Rim,
}

impl Layer {
    const ALL: [Self; 4] = [Self::Card, Self::Face, Self::Shine, Self::Rim];

    fn path(self) -> &'static str {
        match self {
            Self::Card => "tile/card.svg",
            Self::Face => "tile/face.svg",
            Self::Shine => "tile/shine.svg",
            Self::Rim => "tile/rim.svg",
        }
    }

    pub(crate) fn load(path: &str) -> Option<&'static [u8]> {
        let layer = Self::ALL.into_iter().find(|layer| layer.path() == path)?;
        Some(match layer {
            Self::Card => include_bytes!("../assets/tile/card.svg"),
            Self::Face => include_bytes!("../assets/tile/face.svg"),
            Self::Shine => include_bytes!("../assets/tile/shine.svg"),
            Self::Rim => include_bytes!("../assets/tile/rim.svg"),
        })
    }
}

pub(crate) const BADGE: Pixels = px(9.);
/// How far each card sticks out behind the one before, as a share of the size.
const FAN_STEP: f32 = 0.4;
const FAN_ANGLE: f32 = -5.;
/// The last card is this much smaller than the first.
const FAN_SHRINK: f32 = 0.15;

/// Where a card of the fan goes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    x: Pixels,
    scale: f32,
    degrees: f32,
}

fn pose(index: usize, count: usize, size: Pixels) -> Pose {
    if count < 2 {
        return Pose {
            x: px(0.),
            scale: 1.,
            degrees: 0.,
        };
    }
    let (index, count) = (index as f32, count as f32);
    Pose {
        x: size * FAN_STEP * index,
        scale: 1. - FAN_SHRINK * index / (count - 1.),
        degrees: FAN_ANGLE * (count - index) / count,
    }
}

fn card_width(size: Pixels) -> Pixels {
    (size * 1.3).round() + px(2.)
}

/// The width of a fan of `count` tiles.
pub fn deck_width(count: usize, size: Pixels) -> Pixels {
    match count {
        0 => px(0.),
        _ => card_width(size) + size * FAN_STEP * (count - 1) as f32,
    }
}

/// The tiles of a tab, the first in front. `badge` is the color of the dot on it.
pub fn tile_deck(tiles: &[Tile], size: Pixels, badge: Option<Hsla>, cx: &App) -> Div {
    let theme = Theme::get(cx);
    let settings = Settings::get(cx);
    let (width, height) = (card_width(size), size + px(2.));
    let cards = tiles.iter().enumerate().rev().map(|(index, tile)| {
        let pose = pose(index, tiles.len(), size);
        card(tile.chosen(settings, theme), size, pose, theme.dark)
            .absolute()
            .left(pose.x)
            .w(width)
            .h(height)
    });
    div()
        .relative()
        .flex_none()
        .w(deck_width(tiles.len(), size))
        .h(height)
        .children(cards)
        .when_some(badge, |deck, color| {
            let dot = badge_dot(color, theme.surfaces.window).absolute();
            // Without a tile, the dot is alone in the middle.
            deck.child(match tiles.is_empty() {
                true => dot.top((height - BADGE) / 2.).left_0(),
                false => dot.top(px(-2.)).left(width - px(7.)),
            })
        })
}

/// A dot in a ring of the color behind it.
fn badge_dot(color: Hsla, behind: Hsla) -> Div {
    div()
        .size(BADGE)
        .rounded_full()
        .bg(behind)
        .p(px(1.))
        .child(div().size_full().rounded_full().bg(color))
}

fn card(tile: Tile, size: Pixels, pose: Pose, dark: bool) -> Div {
    let turn = Transformation::rotate(radians(pose.degrees.to_radians()))
        .with_scaling(gpui::size(pose.scale, pose.scale));
    let layer = |layer: Layer, color: Hsla| {
        svg()
            .path(SharedString::new_static(layer.path()))
            .absolute()
            .size_full()
            .text_color(color)
            .with_transformation(turn)
    };
    let (outline, rim) = match dark {
        true => (black().opacity(0.5), white().opacity(0.3)),
        false => (black().opacity(0.22), white().opacity(0.55)),
    };
    let glyph = tile
        .glyph
        .view((size * 0.7).round())
        .text_color(rgb(tile.ink))
        .with_transformation(turn);
    div()
        .child(layer(Layer::Card, outline))
        .child(layer(Layer::Face, rgb(tile.fill).into()))
        .child(layer(Layer::Shine, white().opacity(0.16)))
        .child(layer(Layer::Rim, rim))
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(glyph),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_shell_takes_the_colors_of_the_theme() {
        let mut settings = Settings::default();
        let theme = Theme::new(&settings, gpui::WindowAppearance::Dark, &Default::default());
        let other = Tile::new(Glyph::Files, 0x112233);
        assert_eq!(Tile::SHELL.chosen(&settings, &theme), Tile::SHELL);
        settings.shell_icon = ShellIcon::Theme;
        let shell = Tile::SHELL.chosen(&settings, &theme);
        assert_eq!(shell.fill, theme.terminal.background);
        assert_eq!(other.chosen(&settings, &theme), other);
    }

    #[test]
    fn one_tile_stays_straight() {
        let alone = pose(0, 1, px(16.));
        assert_eq!((alone.scale, alone.degrees), (1., 0.));
        assert_eq!(deck_width(1, px(16.)), px(23.));
    }

    #[test]
    fn cards_get_smaller_and_straighter_behind() {
        let poses = [0, 1, 2].map(|index| pose(index, 3, px(16.)));
        assert_eq!(poses[0].degrees, -5.);
        assert!(poses[2].degrees > poses[1].degrees);
        assert_eq!(poses[2].scale, 0.85);
        assert!((deck_width(3, px(16.)) - px(35.8)).abs() < px(0.01));
    }
}
