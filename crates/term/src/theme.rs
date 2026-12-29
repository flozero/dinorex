//! The default colors.

use ghostty_vt::Terminal;
use ghostty_vt::style::{Palette, RgbColor};
use rex_client::StreamTheme;

use crate::Result;

const FOREGROUND: RgbColor = RgbColor {
    r: 0xff,
    g: 0xff,
    b: 0xff,
};
const BACKGROUND: RgbColor = RgbColor {
    r: 0x28,
    g: 0x2c,
    b: 0x34,
};

pub(crate) fn apply(terminal: &mut Terminal, theme: &StreamTheme) -> Result<()> {
    let color = |text: &Option<String>| RgbColor::parse(text.as_deref()?).ok();
    let mut palette = Palette::default();
    for entry in &theme.palette {
        if let Some((index, color)) = parse_entry(entry) {
            palette.0[usize::from(index)] = color;
        }
    }
    terminal
        .set_default_fg_color(Some(color(&theme.foreground).unwrap_or(FOREGROUND)))?
        .set_default_bg_color(Some(color(&theme.background).unwrap_or(BACKGROUND)))?
        .set_default_cursor_color(color(&theme.cursor))?
        .set_default_color_palette(Some(palette))?;
    Ok(())
}

/// Ghostty draws with the colors of the frame before when there are none.
pub(crate) fn set_missing(terminal: &mut Terminal) -> Result<()> {
    if terminal.default_fg_color()?.is_none() {
        terminal.set_default_fg_color(Some(FOREGROUND))?;
    }
    if terminal.default_bg_color()?.is_none() {
        terminal.set_default_bg_color(Some(BACKGROUND))?;
    }
    Ok(())
}

/// Such as `1=ff0000`.
fn parse_entry(entry: &str) -> Option<(u8, RgbColor)> {
    let (index, color) = entry.split_once('=')?;
    let index = index.trim().parse().ok()?;
    Some((index, RgbColor::parse(color).ok()?))
}
