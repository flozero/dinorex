//! The colors of terminals, as `0xRRGGBB`: the server and the programs get them too.

use std::sync::Arc;

/// What programs draw with when they do not choose a color themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalColors {
    pub foreground: u32,
    pub background: u32,
    pub cursor: u32,
    /// The text under a block cursor.
    pub cursor_text: u32,
    pub selection: u32,
    pub selection_text: u32,
    /// Black, red, green, yellow, blue, magenta, cyan and white, then the same but brighter.
    pub ansi: [u32; 16],
    /// The colors 16 to 255. `None`: the ones of xterm.
    pub others: Option<Arc<[u32; 240]>>,
}

impl TerminalColors {
    /// The color with this number, if the theme has it.
    pub fn numbered(&self, index: u8) -> Option<u32> {
        match usize::from(index) {
            index @ 0..16 => Some(self.ansi[index]),
            index => Some(self.others.as_ref()?[index - 16]),
        }
    }

    pub(crate) fn default_for(dark: bool) -> &'static Self {
        if dark { &Self::DARK } else { &Self::LIGHT }
    }

    pub(crate) const DARK: Self = Self {
        foreground: 0xe6edf3,
        background: 0x0d1117,
        cursor: 0x2f81f7,
        cursor_text: 0x6fc1ff,
        selection: 0xe6edf3,
        selection_text: 0x0d1117,
        ansi: [
            0x484f58, 0xff7b72, 0x3fb950, 0xd29922, 0x58a6ff, 0xbc8cff, 0x39c5cf, 0xb1bac4,
            0x6e7681, 0xffa198, 0x56d364, 0xe3b341, 0x79c0ff, 0xd2a8ff, 0x56d4dd, 0xffffff,
        ],
        others: None,
    };

    pub(crate) const LIGHT: Self = Self {
        foreground: 0x1f2328,
        background: 0xffffff,
        cursor: 0x0969da,
        cursor_text: 0x3c9cff,
        selection: 0x1f2328,
        selection_text: 0xffffff,
        ansi: [
            0x24292f, 0xcf222e, 0x116329, 0x9d5c00, 0x0969da, 0x8250df, 0x1b7c83, 0x6e7781,
            0x57606a, 0xa40e26, 0x1a7f37, 0xc47a00, 0x218bff, 0xa475f9, 0x3192aa, 0x8c959f,
        ],
        others: None,
    };
}
