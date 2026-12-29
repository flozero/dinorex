//! The wheel with Ctrl.

use super::*;
use dinorex_ui::{Settings, update_settings};
use gpui::{ScrollDelta, ScrollEvent, point};

fn turn_up(side: &Side, cx: &mut VisualTestContext) -> Pixels {
    let position = side.cell(3.5, 0.5, cx);
    cx.simulate_mouse_move(position, None, Modifiers::control());
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Lines(point(0., 3.)),
        modifiers: Modifiers::control(),
        ..Default::default()
    });
    side.view.read_with(cx, |view, cx| view.font_size(cx))
}

#[gpui::test]
fn ctrl_and_the_wheel_change_the_text_size_unless_the_settings_say_no(cx: &mut TestAppContext) {
    let ([side, _], cx) = open(["text", ""], cx);
    let before = side.view.read_with(cx, |view, cx| view.font_size(cx));
    let larger = turn_up(&side, cx);
    assert!(larger > before);
    let off = |settings: &mut Settings| settings.wheel_font_size = false;
    cx.update(|_, cx| update_settings(cx, off));
    assert_eq!(turn_up(&side, cx), larger);
}
