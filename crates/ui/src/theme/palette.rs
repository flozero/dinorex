//! The colors of the interface, worked out from the ones of a terminal theme.
//!
//! A theme only says the colors of the terminal. The greys between the background and the text,
//! and the accent, come from them as in the Mac app: the parts below are measured on its themes.

use crate::TerminalColors;
use crate::color::{hue, is_dark, mix, most_readable, readable};
use gpui::{Hsla, black, white};

/// The contrast of text that must be read, and of what is less important.
const READABLE: f32 = 4.5;
const QUIET: f32 = 3.;

/// The colors a theme chooses.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// Window background.
    pub canvas: Hsla,
    /// Window background while another window is active.
    pub surface_subtle: Hsla,
    /// Popups and the selected tab.
    pub surface_raised: Hsla,
    /// Focused pane and terminal.
    pub surface: Hsla,
    pub stroke: Hsla,
    pub stroke_subtle: Hsla,
    pub content: Hsla,
    pub content_secondary: Hsla,
    pub content_tertiary: Hsla,
    pub accent: Hsla,
    pub accent_solid: Hsla,
    pub accent_on_solid: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub info: Hsla,
}

/// How far the greys are from the background to the text.
struct Steps {
    subtle: f32,
    stroke_subtle: f32,
    stroke: f32,
}

impl Palette {
    pub fn new(colors: &TerminalColors) -> Self {
        let (surface, content) = (hue(colors.background), hue(colors.foreground));
        let dark = is_dark(surface);
        let steps = if dark {
            Steps {
                subtle: 0.037,
                stroke_subtle: 0.171,
                stroke: 0.276,
            }
        } else {
            Steps {
                subtle: 0.053,
                stroke_subtle: 0.083,
                stroke: 0.202,
            }
        };
        let toward_content = |part: f32| mix(surface, content, part);
        let surface_subtle = toward_content(steps.subtle);
        let (canvas, surface_raised) = if dark {
            (mix(surface, black(), 0.19), toward_content(0.086))
        } else {
            (toward_content(0.031), mix(surface, white(), 0.8))
        };
        // What can be read on this one can be read on the others too.
        let hardest = if dark { surface_raised } else { surface_subtle };
        let text = |color: u32| readable(hue(color), hardest, READABLE);
        let grey = |ratio: f32| {
            // From the background, as far as needed.
            let steps = (1..=100).map(|step| toward_content(step as f32 / 100.));
            let mut enough = steps.filter(|color| crate::color::contrast(*color, hardest) >= ratio);
            enough.next().unwrap_or(content)
        };
        let accent_solid = hue(colors.cursor);
        let on_solid = if dark { surface } else { white() };
        Self {
            canvas,
            surface_subtle,
            surface_raised,
            surface,
            stroke: toward_content(steps.stroke),
            stroke_subtle: toward_content(steps.stroke_subtle),
            content,
            content_secondary: grey(READABLE),
            content_tertiary: grey(QUIET),
            accent: text(colors.cursor),
            accent_solid,
            accent_on_solid: readable(
                most_readable(accent_solid, [on_solid, content]),
                accent_solid,
                READABLE,
            ),
            danger: text(colors.ansi[1]),
            success: text(colors.ansi[2]),
            warning: text(colors.ansi[3]),
            info: text(colors.ansi[4]),
        }
    }
}
