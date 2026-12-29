//! A name that is being changed. Escape leaves the old one.

use crate::workspace::Workspace;
use gpui::{AnyElement, Entity, KeyDownEvent, MouseButton, div, prelude::*};

pub fn rename_field(workspace: &Entity<Workspace>, field: impl IntoElement) -> AnyElement {
    let workspace = workspace.clone();
    div()
        .id("rename-field")
        .w_full()
        .cursor_text()
        // A click in the field must not reach the tab under it.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_key_down(|_, _, cx| cx.stop_propagation())
        .capture_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                workspace.update(cx, |workspace, cx| workspace.cancel_rename(window, cx));
            }
        })
        .child(field)
        .into_any_element()
}
