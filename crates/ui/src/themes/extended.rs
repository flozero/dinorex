//! The colors 16 to 255 of a theme: a cube of 6 x 6 x 6 colors, then 24 greys.
//!
//! The usual ones do not know the theme: a grey of xterm can be hard to see on its background.
//! Here the corners of the cube are the background, the text and the six colors of the theme, and
//! the greys go from the background to the text.

use crate::TerminalColors;
use crate::color::Seen;

/// `given` has the colors that the theme chooses itself, with their numbers.
pub fn extended(colors: &TerminalColors, given: &[(u8, u32)]) -> [u32; 240] {
    let background = Seen::new(colors.background);
    let text = Seen::new(colors.foreground);
    let ansi = |index: usize| Seen::new(colors.ansi[index]);
    // In the order of the numbers: blue counts one, green six and red thirty-six.
    let corners = [
        [[background, ansi(4)], [ansi(2), ansi(6)]],
        [[ansi(1), ansi(5)], [ansi(3), text]],
    ];
    let mut all = [0; 240];
    for (index, color) in all.iter_mut().enumerate() {
        *color = if index < 216 {
            let part = |unit: usize| (index / unit % 6) as f32 / 5.;
            let (red, green, blue) = (part(36), part(6), part(1));
            let line = |ends: [Seen; 2]| ends[0].toward(ends[1], blue);
            let face = |lines: [[Seen; 2]; 2]| line(lines[0]).toward(line(lines[1]), green);
            face(corners[0]).toward(face(corners[1]), red).hex()
        } else {
            let part = (index - 215) as f32 / 25.;
            background.toward(text, part).hex()
        };
    }
    for (index, color) in given {
        if let Some(index) = index.checked_sub(16) {
            all[usize::from(index)] = *color;
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_corners_are_the_colors_of_the_theme() {
        let colors = TerminalColors::DARK;
        let all = extended(&colors, &[(3, 1), (17, 0x123456)]);
        let cube = |red: usize, green: usize, blue: usize| all[red * 36 + green * 6 + blue];
        assert_eq!(cube(0, 0, 0), colors.background);
        assert_eq!(cube(5, 5, 5), colors.foreground);
        assert_eq!(cube(5, 0, 0), colors.ansi[1]);
        assert_eq!(cube(0, 5, 0), colors.ansi[2]);
        assert_eq!(cube(5, 5, 0), colors.ansi[3]);
        assert_eq!(cube(0, 0, 5), colors.ansi[4]);
        assert_eq!(cube(0, 0, 1), 0x123456);
    }

    #[test]
    fn the_greys_go_from_the_background_to_the_text() {
        let light = |color: u32| color & 0xff;
        let dark = extended(&TerminalColors::DARK, &[]);
        assert!(dark[216..].is_sorted_by_key(|color| light(*color)));
        let bright = extended(&TerminalColors::LIGHT, &[]);
        assert!(bright[216..].is_sorted_by_key(|color| u32::MAX - light(*color)));
    }
}
