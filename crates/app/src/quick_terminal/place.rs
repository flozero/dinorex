//! Where the panel is on the screen, and how the compositor hears of it.

use crate::window_frame::FLOATING_INSET;
use dinorex_ui::{QuickEdge, QuickTerminal};
use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{Bounds, Pixels, Size, Window, point, px, size};

/// Between the panel and its edge of the screen.
const GAP: Pixels = px(8.);
/// Smaller, it has no room for a prompt.
const SMALLEST: f32 = 0.2;

/// Over the whole screen.
pub fn covering(keyboard_interactivity: KeyboardInteractivity) -> LayerShellOptions {
    LayerShellOptions {
        namespace: "dinorex-quick-terminal".to_owned(),
        layer: Layer::Overlay,
        anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
        keyboard_interactivity,
        ..Default::default()
    }
}

/// Against its edge, in the middle of it. The window keeps its size when the screen changes, so
/// it never vanishes: margins on every side could leave it no room.
fn pinned(edge: QuickEdge, keyboard: KeyboardInteractivity) -> LayerShellOptions {
    // The shadow can go past the edge of the screen. Only the margin of the edge counts.
    let gap = GAP - FLOATING_INSET;
    LayerShellOptions {
        anchor: match edge {
            QuickEdge::Top => Anchor::TOP,
            QuickEdge::Bottom => Anchor::BOTTOM,
            QuickEdge::Left => Anchor::LEFT,
            QuickEdge::Right => Anchor::RIGHT,
        },
        margin: Some((gap, gap, gap, gap)),
        ..covering(keyboard)
    }
}

/// The size of the panel on a screen with this room.
fn panel_size(settings: &QuickTerminal, screen: Size<Pixels>) -> Size<Pixels> {
    let along = |length: Pixels, share: f32| {
        let most = length - GAP * 2.;
        (length * share.clamp(SMALLEST, 1.)).min(most).round()
    };
    size(
        along(screen.width, settings.width),
        along(screen.height, settings.height),
    )
}

/// The same with its shadow.
pub fn window_size(settings: &QuickTerminal, screen: Size<Pixels>) -> Size<Pixels> {
    let shadow = FLOATING_INSET * 2.;
    panel_size(settings, screen) + size(shadow, shadow)
}

/// Puts the window of the panel in its place on a screen with this room.
pub fn pin(
    window: &Window,
    settings: &QuickTerminal,
    screen: Size<Pixels>,
    keyboard: KeyboardInteractivity,
) {
    let options = pinned(settings.edge, keyboard);
    window.set_layer_shell(&options, window_size(settings, screen));
    let panel = Bounds::new(
        point(FLOATING_INSET, FLOATING_INSET),
        panel_size(settings, screen),
    );
    window.set_input_region(Some(&[panel]));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sized(width: f32, height: f32) -> Size<Pixels> {
        let settings = QuickTerminal {
            width,
            height,
            ..QuickTerminal::default()
        };
        panel_size(&settings, size(px(1000.), px(800.)))
    }

    #[test]
    fn it_stays_on_the_screen_and_big_enough() {
        assert_eq!(sized(0.6, 0.5), size(px(600.), px(400.)));
        assert_eq!(sized(1., 1.), size(px(984.), px(784.)));
        assert_eq!(sized(0., 0.), size(px(200.), px(160.)));
    }

    #[test]
    fn it_hangs_from_one_edge_only() {
        let options = pinned(QuickEdge::Left, KeyboardInteractivity::Exclusive);
        assert_eq!(options.anchor, Anchor::LEFT);
        let (.., left) = options.margin.unwrap();
        assert_eq!(left + FLOATING_INSET, GAP);
    }
}
