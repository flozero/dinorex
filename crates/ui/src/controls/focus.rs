//! Tab, for a window whose first view is not `gpui_base::Root`.

use gpui::{App, Window};
use gpui_base::active_focus_trap;
use gpui_base::input::SelectAll;

/// Goes to the next control, or to the one before. It stays in the innermost focus trap that has
/// the focus, and goes around at its end.
pub fn move_focus(forward: bool, window: &mut Window, cx: &mut App) {
    let step = |window: &mut Window, cx: &mut App| match forward {
        true => window.focus_next(cx),
        false => window.focus_prev(cx),
    };
    let Some(trap) = active_focus_trap(window, cx) else {
        return step(window, cx);
    };
    let first = window.focused(cx);
    loop {
        step(window, cx);
        if trap.contains_focused(window, cx) {
            // In a field, what is typed takes the place of the value. Others ignore it.
            return window.dispatch_action(Box::new(SelectAll), cx);
        }
        // Once around the window: nothing else in the trap takes the focus.
        if window.focused(cx) == first {
            return trap.focus(window, cx);
        }
    }
}
