//! What the program asked for, as far as the mouse and pastes go.

use ghostty_vt::Terminal;
use ghostty_vt::screen::Screen;
use ghostty_vt::terminal::Mode;

use crate::Result;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    /// What the program wants to know of the mouse.
    pub mouse: MouseReports,
    /// It wants pixels, not cells.
    pub mouse_pixels: bool,
    /// The program has a screen of its own, without scrollback.
    pub full_screen: bool,
    /// The wheel must become arrow keys: a full screen program that does not know the mouse.
    pub wheel_is_arrows: bool,
    /// Pastes are marked as such: the program does not take their lines for commands.
    pub bracketed_paste: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum MouseReports {
    /// Nothing: the mouse is for the terminal.
    #[default]
    None,
    Presses,
    /// Also releases.
    Clicks,
    /// Also moves with a button down.
    Drags,
    Moves,
}

impl Modes {
    pub(crate) fn read(terminal: &Terminal) -> Result<Self> {
        let mouse = if !terminal.is_mouse_tracking()? {
            MouseReports::None
        } else if terminal.mode(Mode::ANY_MOUSE)? {
            MouseReports::Moves
        } else if terminal.mode(Mode::BUTTON_MOUSE)? {
            MouseReports::Drags
        } else if terminal.mode(Mode::NORMAL_MOUSE)? {
            MouseReports::Clicks
        } else {
            MouseReports::Presses
        };
        let full_screen = terminal.active_screen()? == Screen::Alternate;
        Ok(Modes {
            full_screen,
            mouse,
            mouse_pixels: terminal.mode(Mode::SGR_PIXELS_MOUSE)?,
            wheel_is_arrows: full_screen
                && mouse == MouseReports::None
                && terminal.mode(Mode::ALT_SCROLL)?,
            bracketed_paste: terminal.mode(Mode::BRACKETED_PASTE)?,
        })
    }
}
