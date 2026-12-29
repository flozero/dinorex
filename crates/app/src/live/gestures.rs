//! Two fingers on the touchpad.

use super::keys::Keyboard;
use super::*;
use gpui::{Modifiers, MouseMoveEvent, PinchEvent, Pixels, PlatformInput, Point, TouchPhase};

impl Keyboard<'_> {
    /// The one on the left.
    fn point_at_a_pane(&mut self) -> Point<Pixels> {
        let position = self
            .app
            .workspace(0, |_, window, _| window.bounds().size.center() * 0.5);
        self.input(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: Modifiers::default(),
        }));
        position
    }

    fn pinch(&mut self, deltas: &[f32]) {
        let position = self.point_at_a_pane();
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

/// A phone that shows the tab gives its size to the panes, until someone is here again.
#[gpui::test]
#[ignore = "needs the rex command"]
fn the_pointer_takes_every_pane_back_from_another_device(cx: &mut TestAppContext) {
    let mut test = Keyboard::start("", 1, cx);
    test.app
        .workspace(0, |_, window, _| window.activate_window());
    test.press("alt-d");
    let session = test.session.clone();
    let blocks: Vec<_> = {
        let state = test.app.state();
        let tab = state.session(&session).unwrap().window(&test.tabs[0]);
        tab.unwrap()
            .blocks()
            .map(|block| block.id.clone())
            .collect()
    };
    assert_eq!(blocks.len(), 2);
    let owned = |test: &mut Keyboard| {
        let state = test.app.state();
        blocks.iter().filter(|block| state.owns(block)).count()
    };
    let options = Options {
        address: test.socket().into(),
        ..Options::default()
    };
    let (phone, _updates) = Rex::start(options).unwrap();
    // The app asks for a pane at most once in a second.
    test.app.rest_for(Duration::from_millis(1100));
    assert_eq!(owned(&mut test), 2);
    phone.own_blocks(&session, &blocks).unwrap();
    test.app.rest_for(Duration::from_millis(500));
    assert_eq!(owned(&mut test), 0);

    test.point_at_a_pane();
    test.app.rest_for(Duration::from_millis(500));
    assert_eq!(owned(&mut test), 2);
}
