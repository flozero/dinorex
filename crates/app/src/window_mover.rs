//! An empty part of the window that moves it, like a title bar.

use gpui::{App, ClickEvent, Div, MouseButton, Stateful, Window, div, prelude::*};

/// Holding this element moves the window, and a double click fills the screen with it.
pub fn moves_window(id: &'static str, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    // The window moves at the pointer's first move: at the press, it would hide the double click.
    let held = window.use_keyed_state((id, 0usize), cx, |_, _| false);
    let (press, release, release_out) = (held.clone(), held.clone(), held.clone());
    div()
        .id(id)
        .on_mouse_down(MouseButton::Left, move |_, _, cx| press.write(cx, true))
        .on_mouse_up(MouseButton::Left, move |_, _, cx| release.write(cx, false))
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            release_out.write(cx, false)
        })
        .on_mouse_move(move |_, window, cx| {
            if *held.read(cx) {
                held.write(cx, false);
                window.start_window_move();
            }
        })
        .on_click(|event: &ClickEvent, window, _| {
            if event.click_count() == 2 {
                window.zoom_window();
            }
        })
}
