//! Text that a program chose, before it is shown outside of its terminal.

/// One line of at most `most` characters, without what could hide or change the rest of it.
pub fn clean(text: &str, most: usize) -> String {
    let visible = text.chars().filter(|letter| !is_hidden(*letter));
    let plain: String = visible
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect();
    let line = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line,
    }
}

/// Letters that take no room, or that change the order of the others.
pub fn is_hidden(letter: char) -> bool {
    matches!(letter, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
        | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_one_short_line() {
        assert_eq!(clean("  Apply\n\tthe  changes? ", 80), "Apply the changes?");
        assert_eq!(clean("one two", 4), "one…");
        assert_eq!(clean("été", 3), "été");
    }

    #[test]
    fn nothing_in_it_acts() {
        assert_eq!(clean("a\u{1b}[31mb\u{7}", 80), "a [31mb");
        assert_eq!(clean("exe.\u{202e}gpj", 80), "exe.gpj");
        assert_eq!(clean("in\u{200b}visible\u{e0041}", 80), "invisible");
    }
}
