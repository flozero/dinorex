//! The color of each part of the window.

use super::Palette;
use crate::color::{hue as hex, mix, most_readable, readable};
use gpui::{Hsla, black, transparent_black, white};

/// The colors of each part of the window, worked out from the palette.
#[derive(Clone, Debug, PartialEq)]
pub struct Surfaces {
    /// Text and icons of the bar, the sidebar and the popups. Panes use the palette.
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub bar_icon: Hsla,
    pub window: Hsla,
    /// The light line inside the window's edge, and its brighter top.
    pub window_rim: Hsla,
    pub window_rim_top: Hsla,
    pub tab_track: Hsla,
    pub tab_selected: Hsla,
    pub tab_selected_border: Hsla,
    pub tab_hover: Hsla,
    pub tab_divider: Hsla,
    /// A round button under the pointer, and while what it opens is open.
    pub button_hover: Hsla,
    pub button_active: Hsla,
    pub pane: Hsla,
    pub pane_border: Hsla,
    /// Before `Settings::inactive_surface_opacity`.
    pub pane_inactive: Hsla,
    pub pane_inactive_border: Hsla,
    pub popup: Hsla,
    pub popup_field: Hsla,
    /// What an empty field says.
    pub placeholder: Hsla,
    /// Behind the name of a page, in the field of a picker.
    pub popup_chip: Hsla,
    pub popup_divider: Hsla,
    /// The card that asks a question, and its thin edge.
    pub card: Hsla,
    pub card_edge: Hsla,
    pub notice: Hsla,
    pub notice_edge: Hsla,
    /// The selected row of a popup.
    pub selection: Hsla,
    pub on_selection: Hsla,
    /// A page of settings: its background, the list of pages beside it, its cards.
    pub page: Hsla,
    pub page_side: Hsla,
    pub page_card: Hsla,
    pub page_card_edge: Hsla,
    /// Behind the text of a field.
    pub page_field: Hsla,
    pub find_bar: Hsla,
    pub find_bar_edge: Hsla,
    /// The match that the find bar is on, and its text.
    pub match_current: Hsla,
    pub on_match_current: Hsla,
    /// The other matches.
    pub match_other: Hsla,
    pub match_other_edge: Hsla,
    /// What the next keys do, after the first ones of a sequence.
    pub hint: Hsla,
    pub hint_edge: Hsla,
    /// The same for a mode.
    pub mode_hint: Hsla,
    pub mode_hint_edge: Hsla,
    /// A minimized floating pane.
    pub capsule: Hsla,
    pub capsule_edge: Hsla,
    /// The chip of a mode that takes the keys, such as copy mode.
    pub key_mode: Hsla,
    pub on_key_mode: Hsla,
}

fn light_line(alpha: f32) -> Hsla {
    white().opacity(alpha)
}

fn dark_line(alpha: f32) -> Hsla {
    black().opacity(alpha)
}

impl Surfaces {
    pub(super) fn dark(palette: &Palette) -> Self {
        let selection = darkened(palette.accent_solid, 0.78);
        Self {
            text: palette.content,
            text_secondary: palette.content_secondary,
            text_tertiary: palette.content_tertiary,
            bar_icon: palette.content_secondary,
            window: palette.canvas,
            window_rim: light_line(0.2),
            window_rim_top: light_line(0.1),
            tab_track: palette.surface_raised,
            tab_selected: light_line(0.05),
            tab_selected_border: light_line(0.12),
            tab_hover: light_line(0.05),
            tab_divider: light_line(0.18),
            button_hover: palette.content.opacity(0.08),
            button_active: palette.content.opacity(0.1),
            pane: palette.surface,
            pane_border: light_line(0.1),
            pane_inactive: transparent_black(),
            pane_inactive_border: light_line(0.07),
            popup: palette.surface_raised,
            popup_field: palette.content.opacity(0.05),
            placeholder: palette.content.opacity(0.5),
            popup_chip: palette.accent.opacity(0.35),
            popup_divider: palette.stroke_subtle,
            card: palette.surface_raised,
            card_edge: palette.stroke,
            notice: palette.surface_raised,
            notice_edge: palette.stroke,
            selection,
            on_selection: readable(
                most_readable(selection, [palette.accent_on_solid, white()]),
                selection,
                4.5,
            ),
            page: palette.surface_subtle,
            page_side: palette.surface_raised,
            page_card: palette.surface,
            page_card_edge: palette.stroke_subtle,
            page_field: dark_line(0.3),
            find_bar: palette.surface,
            find_bar_edge: light_line(0.2),
            match_current: hex(0xe4dc1c),
            on_match_current: hex(0x0d1117),
            match_other: palette.content.opacity(0.14),
            match_other_edge: palette.content.opacity(0.4),
            hint: palette.surface_raised,
            hint_edge: palette.stroke,
            mode_hint: palette.surface,
            mode_hint_edge: palette.stroke,
            capsule: palette.surface_raised,
            capsule_edge: palette.stroke,
            key_mode: hex(0x1a335d),
            on_key_mode: palette.content,
        }
    }

    /// Greys of the Mac app when the theme does not tint the window.
    pub(super) fn dark_neutral(palette: &Palette) -> Self {
        Self {
            text: hex(0xe7e6e4),
            text_secondary: hex(0xa6a5a2),
            text_tertiary: hex(0x858481),
            bar_icon: hex(0xc5c5c3),
            window: hex(0x2b2b29),
            window_rim: transparent_black(),
            tab_track: hex(0x363634),
            tab_selected: hex(0x474843),
            tab_selected_border: hex(0x60615c),
            button_active: hex(0x3b3c39),
            pane_border: hex(0x3a3a3a),
            pane_inactive_border: hex(0x3a3a3a),
            popup: hex(0x2b2b29),
            popup_field: hex(0x323230),
            placeholder: hex(0xa6a5a2),
            popup_chip: hex(0x456486),
            popup_divider: light_line(0.08),
            card: hex(0x464644),
            card_edge: hex(0x6a6a68),
            notice: hex(0x212121),
            notice_edge: hex(0x4c4c4c),
            page: hex(0x363636),
            page_side: hex(0x464644),
            page_card: hex(0x323232),
            page_card_edge: hex(0x535353),
            selection: hex(0x1359bc),
            on_selection: white(),
            hint: hex(0x292d34),
            hint_edge: hex(0x585d65),
            mode_hint: hex(0x0f151b),
            mode_hint_edge: hex(0x2d3a4c),
            capsule: hex(0x1e1e1e),
            capsule_edge: hex(0x393939),
            ..Self::dark(palette)
        }
    }

    pub(super) fn light(palette: &Palette) -> Self {
        Self {
            text: palette.content,
            text_secondary: palette.content_secondary,
            text_tertiary: palette.content_tertiary,
            bar_icon: palette.content_secondary,
            window: palette.canvas,
            window_rim: dark_line(0.1),
            window_rim_top: transparent_black(),
            tab_track: palette.content.opacity(0.05),
            tab_selected: palette.surface_raised,
            tab_selected_border: palette.content.opacity(0.1),
            tab_hover: palette.content_secondary.opacity(0.06),
            tab_divider: dark_line(0.135),
            button_hover: palette.content.opacity(0.08),
            button_active: palette.content.opacity(0.1),
            pane: palette.surface,
            pane_border: palette.stroke.opacity(0.7),
            pane_inactive: transparent_black(),
            pane_inactive_border: palette.stroke.opacity(0.5),
            popup: palette.surface_raised,
            popup_field: palette.content.opacity(0.05),
            placeholder: palette.content.opacity(0.5),
            popup_chip: palette.accent.opacity(0.18),
            popup_divider: palette.stroke_subtle,
            card: hex(0xf5f7f6),
            card_edge: dark_line(0.14),
            notice: hex(0xfbfaf8),
            notice_edge: dark_line(0.14),
            selection: palette.accent_solid,
            on_selection: palette.accent_on_solid,
            page: palette.canvas,
            page_side: palette.surface_raised,
            page_card: palette.content.opacity(0.03),
            page_card_edge: palette.stroke_subtle,
            page_field: palette.surface_raised,
            find_bar: palette.surface,
            find_bar_edge: dark_line(0.18),
            match_current: hex(0xffe63d),
            on_match_current: palette.content,
            match_other: palette.content.opacity(0.08),
            match_other_edge: palette.content.opacity(0.3),
            hint: palette.surface_raised,
            hint_edge: dark_line(0.14),
            mode_hint: palette.surface_raised,
            mode_hint_edge: dark_line(0.14),
            capsule: palette.surface_raised,
            capsule_edge: dark_line(0.1),
            key_mode: hex(0xd6e6fb),
            on_key_mode: palette.accent,
        }
    }

    /// Panes on the background of the theme, in a window that keeps its greys.
    pub(super) fn with_pane(self, background: Hsla) -> Self {
        Self {
            pane: background,
            pane_inactive: mix(background, self.window, 0.3),
            find_bar: background,
            ..self
        }
    }

    /// Without the edges that catch the light.
    pub(super) fn flat(self) -> Self {
        Self {
            window_rim: transparent_black(),
            window_rim_top: transparent_black(),
            tab_selected_border: transparent_black(),
            pane_border: self.pane_inactive_border,
            ..self
        }
    }

    /// Lets the desktop show behind the window and the panes. Text and edges stay.
    pub(super) fn transparent(self, part: f32) -> Self {
        let left = 1. - part.clamp(0., 1.);
        Self {
            window: self.window.opacity(left),
            pane: self.pane.opacity(left),
            pane_inactive: self.pane_inactive.opacity(left),
            ..self
        }
    }
}

/// Multiplies the red, green and blue of a color.
fn darkened(color: Hsla, factor: f32) -> Hsla {
    let mut color = color.to_rgb();
    color.r *= factor;
    color.g *= factor;
    color.b *= factor;
    color.into()
}
