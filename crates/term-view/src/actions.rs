//! What the app can run in a terminal, from its shortcuts and its menus.

use gpui::{App, KeyBinding, actions};

/// The key context of a terminal, for bindings.
pub const KEY_CONTEXT: &str = "Terminal";
/// It is there too in copy mode. Its keys are in [`COPY_MODE_KEYS`](crate::COPY_MODE_KEYS).
pub const COPY_MODE_CONTEXT: &str = "CopyMode";

actions!(
    terminal,
    [
        Copy,
        /// Does nothing in a terminal: its text is not ours. It keeps the key from the program.
        Cut,
        Paste,
        SelectAll,
        /// Opens the link of the last [`TerminalEvent::Menu`](crate::TerminalEvent::Menu).
        OpenLink,
        /// Copies it.
        CopyLink,
        /// Shows its file in the file manager.
        RevealLink,
        /// Shows it without opening it.
        PreviewLink,
        ScrollPageUp,
        ScrollPageDown,
        ScrollToTop,
        ScrollToBottom,
        IncreaseFontSize,
        DecreaseFontSize,
        ResetFontSize,
        IncreaseAllFontSizes,
        DecreaseAllFontSizes,
        ResetAllFontSizes,
    ]
);

/// Shortcuts for a program that has none, such as the example. The app has its own.
pub fn bind(cx: &mut App) {
    let context = Some(KEY_CONTEXT);
    // Copy mode selects with these keys.
    let to_scroll = Some("Terminal && !CopyMode");
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-c", Copy, context),
        KeyBinding::new("copy", Copy, context),
        KeyBinding::new("ctrl-shift-x", Cut, context),
        KeyBinding::new("ctrl-shift-v", Paste, context),
        KeyBinding::new("paste", Paste, context),
        KeyBinding::new("ctrl-shift-a", SelectAll, context),
        KeyBinding::new("shift-pageup", ScrollPageUp, to_scroll),
        KeyBinding::new("shift-pagedown", ScrollPageDown, to_scroll),
        KeyBinding::new("ctrl-shift-home", ScrollToTop, context),
        KeyBinding::new("ctrl-shift-end", ScrollToBottom, context),
        KeyBinding::new("ctrl-=", IncreaseFontSize, context),
        // Shift and equal, or a plus key.
        KeyBinding::new("ctrl-+", IncreaseFontSize, context),
        KeyBinding::new("ctrl--", DecreaseFontSize, context),
        KeyBinding::new("ctrl-0", ResetFontSize, context),
        KeyBinding::new("ctrl-alt-=", IncreaseAllFontSizes, context),
        KeyBinding::new("ctrl-alt-+", IncreaseAllFontSizes, context),
        KeyBinding::new("ctrl-alt--", DecreaseAllFontSizes, context),
        KeyBinding::new("ctrl-alt-0", ResetAllFontSizes, context),
    ]);
}
