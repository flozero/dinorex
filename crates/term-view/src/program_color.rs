//! The colors that a program gives to the edges of the grid, for the space around it.

use dinorex_term::{Frame, Line, Rgb, Run};
use dinorex_ui::PaddingColor;

/// What the padding takes from the program.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    /// The colors of the cells go on into the padding.
    pub spread: bool,
    /// The program has this color all around.
    pub color: Option<Rgb>,
}

impl Edges {
    pub fn of(frame: &Frame, setting: PaddingColor) -> Self {
        let looks = match setting {
            PaddingColor::Off => false,
            PaddingColor::Automatic => frame.modes.full_screen,
            PaddingColor::Always => true,
        };
        if !looks || frame.lines.is_empty() {
            return Self::default();
        }
        let column = |column: u16| {
            let lines = frame.lines.iter();
            most(lines.map(|line| (background(&line.row.runs, column), 1)))
        };
        let is_filled = |line: &Line| {
            let runs = line.row.runs.iter();
            let filled = runs.filter(|run| run.style.background.is_some());
            let cells: usize = filled.map(|run| run.columns.len()).sum();
            cells * 2 > usize::from(frame.columns)
        };
        let sides = [column(0), column(frame.columns.saturating_sub(1))];
        // More than half: the line of the cursor or a bar can have another color.
        let sides = sides.map(|side| side.filter(|(_, rows)| rows * 2 > frame.lines.len()));
        let is_painted =
            frame.lines.first().is_some_and(is_filled) && frame.lines.last().is_some_and(is_filled);
        match sides {
            [Some((left, _)), Some((right, _))] if is_painted => Edges {
                spread: true,
                color: (left == right).then_some(left),
            },
            _ => Edges {
                spread: setting == PaddingColor::Always,
                color: None,
            },
        }
    }
}

fn background(runs: &[Run], column: u16) -> Option<Rgb> {
    let run = runs.iter().find(|run| run.columns.contains(&column))?;
    run.style.background
}

/// The color with the most cells, among the ones that have a color.
fn most(cells: impl Iterator<Item = (Option<Rgb>, usize)>) -> Option<(Rgb, usize)> {
    let mut counts: Vec<(Rgb, usize)> = Vec::new();
    for (color, count) in cells {
        let Some(color) = color else { continue };
        match counts.iter_mut().find(|(known, _)| *known == color) {
            Some((_, total)) => *total += count,
            None => counts.push((color, count)),
        }
    }
    counts.into_iter().max_by_key(|(_, count)| *count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dinorex_term::Screen;

    const FULL: &str = "\x1b[?1049h";
    const BLUE: &str = "\x1b[48;2;0;0;200m";
    const RED: &str = "\x1b[48;2;200;0;0m";

    fn edges(text: &str, setting: PaddingColor) -> Edges {
        let mut screen = Screen::new(20, 6).unwrap();
        screen.write(text.as_bytes());
        Edges::of(&screen.frame().unwrap(), setting)
    }

    fn automatic(text: &str) -> Edges {
        edges(text, PaddingColor::Automatic)
    }

    const NOTHING: Edges = Edges {
        spread: false,
        color: None,
    };

    #[test]
    fn a_program_that_paints_the_screen_gives_its_color() {
        let blue = Some(Rgb { r: 0, g: 0, b: 200 });
        let all = format!("{FULL}{BLUE}\x1b[2J");
        assert_eq!(automatic(&all).color, blue);
        // The line of the cursor at the top, or a bar at the bottom.
        assert_eq!(automatic(&format!("{all}\x1b[H{RED}\x1b[K")).color, blue);
        let both = format!("{all}\x1b[H{RED}\x1b[K\x1b[6H\x1b[K");
        assert_eq!(automatic(&both).color, blue);
        assert_eq!(edges(&all, PaddingColor::Off), NOTHING);
    }

    #[test]
    fn a_part_in_color_does_not() {
        assert_eq!(automatic(&format!("{BLUE}\x1b[2J")), NOTHING);
        assert_eq!(automatic(FULL), NOTHING);
        assert_eq!(automatic(&format!("{FULL}\x1b[6H{BLUE}\x1b[K")), NOTHING);
        let bars = format!("{FULL}{BLUE}\x1b[H\x1b[K\x1b[6H\x1b[K");
        assert_eq!(automatic(&bars), NOTHING);
        assert!(edges(&bars, PaddingColor::Always).spread);
    }

    #[test]
    fn two_colors_side_by_side_go_on_but_are_not_one() {
        let mut text = format!("{FULL}{BLUE}\x1b[2J{RED}");
        for row in 1..=6 {
            text += &format!("\x1b[{row}H        ");
        }
        let edges = automatic(&text);
        assert!(edges.spread && edges.color.is_none());
    }
}
