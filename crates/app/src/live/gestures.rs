//! Two fingers on the touchpad.

use super::keys::Keyboard;
use super::*;
use gpui::{Modifiers, MouseMoveEvent, PinchEvent, PlatformInput, TouchPhase};

impl Keyboard<'_> {
    fn pinch(&mut self, deltas: &[f32]) {
        let position = self
            .app
            .workspace(0, |_, window, _| window.bounds().size.center() * 0.5);
        self.input(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: Modifiers::default(),
        }));
        let start = std::iter::once((TouchPhase::Started, 0.));
        let moves = deltas.iter().map(|delta| (TouchPhase::Moved, *delta));
        let end = std::iter::once((TouchPhase::Ended, 0.));
        for (phase, delta) in start.chain(moves).chain(end) {
            self.input(PlatformInput::Pinch(PinchEvent {
                position,
                delta,
                modifiers: Modifiers::default(),
                phase,
            }));
        }
        self.app.rest();
    }
}

#[gpui::test]
#[ignore = "needs the rex command"]
fn fingers_zoom_a_pane_and_put_it_back(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.press("alt-d");
    test.pinch(&[0.05, 0.05]);
    assert!(!test.is_zoomed());
    test.pinch(&[0.15, 0.15, 0.5]);
    assert!(test.is_zoomed());
    // It is already as large as it can be.
    test.pinch(&[0.5]);
    assert!(test.is_zoomed());
    test.pinch(&[-0.15, -0.15]);
    assert!(!test.is_zoomed());

    test.app
        .change_settings(|settings| settings.touchpad_gestures = false);
    test.pinch(&[0.5]);
    assert!(!test.is_zoomed());
}
