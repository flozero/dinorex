//! Themes in the format of Ghostty, also the one of the files we write.

use super::ThemeFile;
use crate::TerminalColors;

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
    put("", &lines(theme))
}

/// Puts what the user has changed from `before` to `after` in the text of the file. The rest stays
/// as it is there, with what was edited by hand meanwhile.
pub fn rewrite(text: &str, before: &ThemeFile, after: &ThemeFile) -> Result<String, String> {
    let in_file = |text: &str| Ok::<_, String>(lines(&parse(&before.name, text)?));
    let (old, now) = (lines(before), in_file(text)?);
    let mut changed = lines(after);
    let mut kept = changed.clone();
    changed.retain(|line| !old.contains(line));
    let gone = before.given.iter().map(|(index, _)| *index);
    let gone = gone.filter(|index| *index >= 16 && !after.chooses(*index));
    let gone: Vec<_> = gone.map(|index| format!("palette = {index}=")).collect();
    let is_gone = |line: &&str| start(line).is_some_and(|start| gone.contains(&start));
    let left: Vec<_> = text.lines().filter(|line| !is_gone(line)).collect();
    let text = put(&left.join("\n"), &changed);
    // A color that the file does not have is the same as another one. It does not follow that one:
    // the user saw it stay.
    let new = in_file(&text)?;
    kept.retain(|line| now.contains(line) && !new.contains(line));
    Ok(put(&text, &kept))
}

/// How each line of a theme starts, and its color.
fn lines(theme: &ThemeFile) -> Vec<(String, u32)> {
    let colors = &theme.colors;
    let named = [
        ("background = ", colors.background),
        ("foreground = ", colors.foreground),
        ("cursor-color = ", colors.cursor),
        ("cursor-text = ", colors.cursor_text),
        ("selection-background = ", colors.selection),
        ("selection-foreground = ", colors.selection_text),
    ];
    let named = named.map(|(start, color)| (start.to_owned(), color));
    let more = theme.given.iter().filter(|(index, _)| *index >= 16);
    let numbered = (0..).zip(colors.ansi).chain(more.copied());
    let numbered = numbered.map(|(index, color)| (format!("palette = {index}="), color));
    named.into_iter().chain(numbered).collect()
}

/// How we would write the start of this line.
fn start(line: &str) -> Option<String> {
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    if key != "palette" {
        return Some(format!("{key} = "));
    }
    let (index, _) = value.trim().trim_matches('"').split_once('=')?;
    let index: u8 = index.trim().parse().ok()?;
    Some(format!("palette = {index}="))
}

fn put(text: &str, colors: &[(String, u32)]) -> String {
    let mut lines: Vec<_> = text.lines().map(str::to_owned).collect();
    for (wanted, color) in colors {
        let line = format!("{wanted}#{color:06x}");
        // When a color is there twice, the last one counts.
        let mut same = lines.iter_mut().rev();
        match same.find(|line| start(line).as_ref() == Some(wanted)) {
            Some(same) => *same = line,
            None => lines.push(line),
        }
    }
    lines.push(String::new());
    lines.join("\n")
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
    fn a_color_from_16_is_changed_alone_and_given_back() {
        let before = parse("Mine", TEXT).unwrap();
        let mut after = before.clone();
        after.set_numbered(20, None);
        after.set_numbered(200, Some(0x123456));
        let text = rewrite(TEXT, &before, &after).unwrap();
        assert!(!text.contains("palette = 20"));
        assert!(text.contains("palette = 200=#123456"));
        assert!(text.contains("# A comment = here") && text.contains("font-size = 13"));
        let again = parse("Mine", &text).unwrap();
        assert!(again.chooses(200) && !again.chooses(20));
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
