//! Text that a program chose, for a card where the user must see all that it does.

use gpui::SharedString;

/// How many letters fit in a line, and how many lines.
#[derive(Clone, Copy)]
pub struct Room {
    pub letters: usize,
    pub lines: usize,
}

/// Cuts at the edge and not between words: spaces in the text cannot push its end out of the card.
pub fn in_lines(texts: Vec<String>, letters: usize) -> Vec<SharedString> {
    let mut lines = Vec::new();
    for text in texts {
        let mut line = String::new();
        let mut width = 0;
        for character in text.chars() {
            // Any other letter can be a wide one.
            let own = if character.is_ascii() { 1 } else { 2 };
            if width + own > letters && !line.is_empty() {
                lines.push(std::mem::take(&mut line).into());
                width = 0;
            }
            line.push(character);
            width += own;
        }
        lines.push(line.into());
    }
    lines
}

/// The start and the end of a long text, and how much is between them.
pub fn shortened(text: &str, most: usize) -> Vec<String> {
    let letters: Vec<char> = text.chars().collect();
    if letters.len() <= most {
        return vec![text.to_owned()];
    }
    let part = |letters: &[char]| letters.iter().collect::<String>();
    let (start, rest) = letters.split_at(most / 2);
    let (left_out, end) = rest.split_at(rest.len() - most / 2);
    let left_out = format!("… {} more characters …", left_out.len());
    vec![part(start), left_out, part(end)]
}

/// The characters that hide, or that move the ones around them, are written as `\u{202e}`.
pub fn visible(line: &str) -> String {
    let mut shown = String::with_capacity(line.len());
    for character in line.chars() {
        match character {
            '\t' => shown.push(' '),
            _ if character.is_control() || hides(character) || turns(character) => {
                shown.extend(character.escape_unicode())
            }
            _ => shown.push(character),
        }
    }
    shown
}

/// It takes no room on screen, or it is for the order of the others.
fn hides(character: char) -> bool {
    matches!(character, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}

/// A letter that is written from right to left: the ones beside it would change places.
fn turns(character: char) -> bool {
    matches!(character, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}'
        | '\u{fe70}'..='\u{fefe}' | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_is_cut_at_the_edge() {
        let lines = in_lines(vec!["ab   cdef".into(), "é漢x".into(), String::new()], 4);
        assert_eq!(lines, ["ab  ", " cde", "f", "é漢", "x", ""]);
    }
}
