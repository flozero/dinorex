//! Themes in the format of Ghostty, also the one of the files we write.

use super::ThemeFile;
use crate::TerminalColors;
use std::fmt::Write;

/// The colors of a theme file, without a check of what it must have.
#[derive(Default)]
pub struct Parts {
    pub foreground: Option<u32>,
    pub background: Option<u32>,
    pub cursor: Option<u32>,
    pub cursor_text: Option<u32>,
    pub selection: Option<u32>,
    pub selection_text: Option<u32>,
    pub palette: Vec<(u8, u32)>,
}

/// What a theme without them has: the first colors of xterm.
const ANSI: [u32; 16] = [
    0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x0000ee, 0xcd00cd, 0x00cdcd, 0xe5e5e5, //
    0x7f7f7f, 0xff0000, 0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
];

impl Parts {
    /// The error is a sentence for the user.
    pub fn theme(self, name: &str) -> Result<ThemeFile, String> {
        let missing = |what: &str| format!("The theme \"{name}\" has no {what} color.");
        let background = self.background.ok_or_else(|| missing("background"))?;
        let foreground = self.foreground.ok_or_else(|| missing("text"))?;
        let mut ansi = ANSI;
        for (index, color) in &self.palette {
            if let Some(place) = ansi.get_mut(usize::from(*index)) {
                *place = *color;
            }
        }
        Ok(ThemeFile {
            name: name.to_owned().into(),
            colors: TerminalColors {
                foreground,
                background,
                cursor: self.cursor.unwrap_or(foreground),
                cursor_text: self.cursor_text.unwrap_or(background),
                selection: self.selection.unwrap_or(foreground),
                selection_text: self.selection_text.unwrap_or(background),
                ansi,
                others: None,
            },
            given: self.palette,
            file: None,
        })
    }
}

/// Other settings of Ghostty in the file are skipped. A color that cannot be read is an error.
pub fn parse(name: &str, text: &str) -> Result<ThemeFile, String> {
    let mut parts = Parts::default();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if line.starts_with('#') {
            continue;
        }
        let value = value.trim().trim_matches('"');
        let wrong = || format!("Line {} of \"{name}\" has no color: {value}.", index + 1);
        if key.trim() == "palette" {
            let entry = value.split_once('=').and_then(|(index, color)| {
                let index = index.trim().parse().ok()?;
                Some((index, color_of(color)?))
            });
            parts.palette.push(entry.ok_or_else(wrong)?);
            continue;
        }
        let part = match key.trim() {
            "foreground" => &mut parts.foreground,
            "background" => &mut parts.background,
            "cursor-color" => &mut parts.cursor,
            "cursor-text" => &mut parts.cursor_text,
            "selection-background" => &mut parts.selection,
            "selection-foreground" => &mut parts.selection_text,
            _ => continue,
        };
        // Newer files can say `cell-foreground`: the color is then the one of a theme without it.
        *part = match value.starts_with("cell-") {
            true => None,
            false => Some(color_of(value).ok_or_else(wrong)?),
        };
    }
    parts.theme(name)
}

/// `#rgb` or `#rrggbb`, with or without the `#`.
pub fn color_of(text: &str) -> Option<u32> {
    let text = text.trim().trim_start_matches('#');
    let value = u32::from_str_radix(text, 16).ok()?;
    match text.len() {
        6 => Some(value),
        3 => Some((value >> 8 & 15) * 0x110000 + (value >> 4 & 15) * 0x1100 + (value & 15) * 0x11),
        _ => None,
    }
}

pub fn write(theme: &ThemeFile) -> String {
    let colors = &theme.colors;
    let mut text = String::new();
    let mut line = |key: &str, color: u32| {
        // Writing to a string cannot fail.
        let _ = writeln!(text, "{key} = #{color:06x}");
    };
    line("background", colors.background);
    line("foreground", colors.foreground);
    line("cursor-color", colors.cursor);
    line("cursor-text", colors.cursor_text);
    line("selection-background", colors.selection);
    line("selection-foreground", colors.selection_text);
    let more = theme.given.iter().filter(|(index, _)| *index >= 16);
    let first = colors.ansi.iter().enumerate();
    let first = first.map(|(index, color)| (index as u8, *color));
    for (index, color) in first.chain(more.copied()) {
        let _ = writeln!(text, "palette = {index}=#{color:06x}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "
# A comment = here
background = #101010
foreground = eee
cursor-color = \"#ff0000\"
cursor-text = cell-background
font-size = 13
palette = 1=#aa0000
palette = 20 = #00aa00
";

    #[test]
    fn a_file_is_read_and_written_the_same() {
        let theme = parse("Mine", TEXT).unwrap();
        let colors = &theme.colors;
        assert_eq!((colors.background, colors.foreground), (0x101010, 0xeeeeee));
        assert_eq!((colors.cursor, colors.cursor_text), (0xff0000, 0x101010));
        assert_eq!(
            (colors.selection, colors.selection_text),
            (0xeeeeee, 0x101010)
        );
        assert_eq!(colors.ansi[1], 0xaa0000);
        assert_eq!(colors.ansi[2], ANSI[2]);
        let again = parse("Mine", &write(&theme)).unwrap();
        assert_eq!(again.colors, theme.colors);
        assert!(again.given.contains(&(20, 0x00aa00)));
    }

    #[test]
    fn mistakes_are_told() {
        let error = |text: &str| parse("Mine", text).unwrap_err();
        assert!(error("background = #000000").contains("text color"));
        assert!(error("background = #00000").contains("Line 1"));
        assert!(error("\npalette = 300=#000000").contains("Line 2"));
        assert!(error("palette = red").contains("red"));
    }
}
