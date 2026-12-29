//! One line of text to type in, without a frame.

use crate::Theme;
use gpui::{App, Entity, Hsla, IntoElement};
use gpui_base::Input;
use gpui_base::input::{InputEditorStyle, InputState};

/// The field takes the text style of its parent.
pub fn text_field(state: &Entity<InputState>, cx: &mut App) -> impl IntoElement + use<> {
    let surfaces = &Theme::get(cx).surfaces;
    let (color, placeholder) = (surfaces.text, surfaces.placeholder);
    styled_field(state, color, placeholder, cx)
}

/// The same, for a field on another background than the window's.
pub fn text_field_colored(
    state: &Entity<InputState>,
    color: Hsla,
    cx: &mut App,
) -> impl IntoElement + use<> {
    styled_field(state, color, color.opacity(0.5), cx)
}

fn styled_field(
    state: &Entity<InputState>,
    color: Hsla,
    placeholder: Hsla,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let theme = Theme::get(cx);
    let style = InputEditorStyle {
        foreground: color,
        muted_foreground: placeholder,
        caret: theme.palette.accent,
        selection: theme.palette.accent.opacity(0.35),
        ..Default::default()
    };
    state.update(cx, |state, _| state.set_editor_style(style));
    Input::new(state)
}
