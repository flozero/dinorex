//! Box drawing, U+2500 to U+257F. The way lines join comes from Ghostty (MIT license).

use super::Canvas;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    None,
    Light,
    Heavy,
    Double,
}

use Line::{Double, Heavy, Light, None as Nothing};

/// The lines that leave the center: up, right, down and left. 1 is light, 2 heavy, 3 double.
const FROM_2500: &str = "\
    0101 0202 1010 2020 0000 0000 0000 0000 0000 0000 0000 0000 0110 0210 0120 0220 \
    0011 0012 0021 0022 1100 1200 2100 2200 1001 1002 2001 2002 1110 1210 2110 1120 \
    2120 2210 1220 2220 1011 1012 2011 1021 2021 2012 1022 2022 0111 0112 0211 0212 \
    0121 0122 0221 0222 1101 1102 1201 1202 2101 2102 2201 2202 1111 1112 1211 1212 \
    2111 1121 2121 2112 2211 1122 1221 2212 1222 2122 2221 2222 0000 0000 0000 0000 \
    0303 3030 0310 0130 0330 0013 0031 0033 1300 3100 3300 1003 3001 3003 1310 3130 \
    3330 1013 3031 3033 0313 0131 0333 1303 3101 3303 1313 3131 3333 0000 0000 0000 \
    0000 0000 0000 0000 0001 1000 0100 0010 0002 2000 0200 0020 0201 1020 0102 2010";

pub fn draw(character: char, canvas: &mut Canvas) -> bool {
    match character {
        '┄' => dashes(canvas, 3, Light, true),
        '┅' => dashes(canvas, 3, Heavy, true),
        '┆' => dashes(canvas, 3, Light, false),
        '┇' => dashes(canvas, 3, Heavy, false),
        '┈' => dashes(canvas, 4, Light, true),
        '┉' => dashes(canvas, 4, Heavy, true),
        '┊' => dashes(canvas, 4, Light, false),
        '┋' => dashes(canvas, 4, Heavy, false),
        '╌' => dashes(canvas, 2, Light, true),
        '╍' => dashes(canvas, 2, Heavy, true),
        '╎' => dashes(canvas, 2, Light, false),
        '╏' => dashes(canvas, 2, Heavy, false),
        '╭' => arc(canvas, 1.0, 1.0),
        '╮' => arc(canvas, -1.0, 1.0),
        '╯' => arc(canvas, -1.0, -1.0),
        '╰' => arc(canvas, 1.0, -1.0),
        '╱' => canvas.stroke(&[(0.0, 1.0), (1.0, 0.0)]),
        '╲' => canvas.stroke(&[(0.0, 0.0), (1.0, 1.0)]),
        '╳' => {
            canvas.stroke(&[(0.0, 1.0), (1.0, 0.0)]);
            canvas.stroke(&[(0.0, 0.0), (1.0, 1.0)]);
        }
        '\u{2500}'..='\u{257F}' => join(canvas, arms(character)),
        _ => return false,
    }
    true
}

fn arms(character: char) -> [Line; 4] {
    // Each entry is four digits and a space.
    let start = (character as usize - 0x2500) * 5;
    let digits = &FROM_2500.as_bytes()[start..start + 4];
    [0, 1, 2, 3].map(|side| match digits[side] {
        b'1' => Light,
        b'2' => Heavy,
        b'3' => Double,
        _ => Nothing,
    })
}

/// Where lines cross one side of the cell, in pixels.
struct Band {
    light: (i32, i32),
    heavy: (i32, i32),
    double: (i32, i32),
}

impl Band {
    fn new(length: i32, line: i32) -> Self {
        let centered = |width: i32| {
            let start = (length - width) / 2;
            (start, start + width)
        };
        let light = centered(line);
        Band {
            light,
            heavy: centered(line * 2),
            double: (light.0 - line, light.1 + line),
        }
    }

    /// Where the lines that cross this band stop, coming from after it and from before it.
    /// `sides` are the lines of the band. `through` says that the same line goes on behind it.
    fn stops(&self, sides: [Line; 2], through: bool) -> (i32, i32) {
        let has = |line| sides.contains(&line);
        if has(Heavy) {
            self.heavy
        } else if sides[0] != sides[1] || through {
            if has(Double) { self.double } else { self.light }
        } else if has(Double) {
            self.light
        } else {
            (self.light.1, self.light.0)
        }
    }
}

fn join(canvas: &mut Canvas, [up, right, down, left]: [Line; 4]) {
    let (width, height) = (canvas.width, canvas.height);
    let line = canvas.cell.line as i32;
    let across = Band::new(width, line);
    let along = Band::new(height, line);

    let (down_start, up_end) = along.stops([left, right], up == down);
    let (right_start, left_end) = across.stops([up, down], left == right);
    // A double line stops at the near line of another double one.
    let or = |other: Line, near: i32, far: i32| if other == Double { near } else { far };

    for (arm, from, to, near) in [
        (up, 0, up_end, along.light.0),
        (down, down_start, height, along.light.1),
    ] {
        let ends = |side: Line| {
            if from == 0 {
                (0, or(side, near, to))
            } else {
                (or(side, near, from), height)
            }
        };
        match arm {
            Nothing => {}
            Light => canvas.rect(across.light.0, from, across.light.1, to),
            Heavy => canvas.rect(across.heavy.0, from, across.heavy.1, to),
            Double => {
                let (start, end) = ends(left);
                canvas.rect(across.double.0, start, across.light.0, end);
                let (start, end) = ends(right);
                canvas.rect(across.light.1, start, across.double.1, end);
            }
        }
    }
    for (arm, from, to, near) in [
        (left, 0, left_end, across.light.0),
        (right, right_start, width, across.light.1),
    ] {
        let ends = |side: Line| {
            if from == 0 {
                (0, or(side, near, to))
            } else {
                (or(side, near, from), width)
            }
        };
        match arm {
            Nothing => {}
            Light => canvas.rect(from, along.light.0, to, along.light.1),
            Heavy => canvas.rect(from, along.heavy.0, to, along.heavy.1),
            Double => {
                let (start, end) = ends(up);
                canvas.rect(start, along.double.0, end, along.light.0);
                let (start, end) = ends(down);
                canvas.rect(start, along.light.1, end, along.double.1);
            }
        }
    }
}

fn dashes(canvas: &mut Canvas, count: i32, weight: Line, horizontal: bool) {
    let line = canvas.cell.line as i32;
    let (length, other) = if horizontal {
        (canvas.width, canvas.height)
    } else {
        (canvas.height, canvas.width)
    };
    let band = Band::new(other, line);
    let (side, end) = if weight == Heavy {
        band.heavy
    } else {
        band.light
    };
    // The gaps are at most half of the cell, and the same from one cell to the next.
    let gap = (length / (2 * count)).min(line.max(4));
    let dashes = length - gap * count;
    let mut at = if horizontal { gap / 2 } else { 0 };
    for index in 0..count {
        let dash = dashes / count + i32::from(index < dashes % count);
        if horizontal {
            canvas.rect(at, side, at + dash, end);
        } else {
            canvas.rect(side, at, end, at + dash);
        }
        at += dash + gap;
    }
}

/// A rounded corner. Its two ends leave the center to the right or left, and down or up.
fn arc(canvas: &mut Canvas, right: f32, down: f32) {
    let line = canvas.cell.line as i32;
    let middle = |length: i32| Band::new(length, line).light.0 as f32 + line as f32 / 2.0;
    let (x, y) = (middle(canvas.width), middle(canvas.height));
    let edge_x = if right > 0.0 { canvas.width } else { 0 };
    let edge_y = if down > 0.0 { canvas.height } else { 0 };
    let radius = canvas.width.min(canvas.height) as f32 / 2.0;
    let (turn_x, turn_y) = (x + right * radius, y + down * radius);
    // How round it is: 0.25 is Ghostty's.
    let (near_x, near_y) = (x + right * radius * 0.25, y + down * radius * 0.25);
    canvas.stroke_path(&format!(
        "M{x} {edge_y}L{x} {turn_y}C{x} {near_y} {near_x} {y} {turn_x} {y}L{edge_x} {y}"
    ));
}

#[cfg(test)]
mod tests {
    use super::super::{SpriteCell, svg};
    use super::*;

    #[test]
    fn the_table_covers_the_range() {
        assert_eq!(FROM_2500.split(' ').count(), 128);
        assert!(FROM_2500.split(' ').all(|entry| entry.len() == 4));
        assert!(arms('┼') == [Light; 4]);
        assert!(arms('╚') == [Double, Double, Nothing, Nothing]);
        assert!(arms('╿') == [Heavy, Nothing, Light, Nothing]);
    }

    #[test]
    fn lines_reach_the_edges_at_every_size() {
        for width in 5..24 {
            for height in 10..48 {
                let cell = SpriteCell {
                    width,
                    height,
                    line: width.div_ceil(12),
                };
                let across = svg('─', cell).unwrap();
                let widths: Vec<u32> = numbers(&across, " width=\"").skip(1).collect();
                // Two halves that meet or overlap.
                assert!(widths.iter().sum::<u32>() >= width, "{across}");
                let down = svg('│', cell).unwrap();
                let heights: Vec<u32> = numbers(&down, " height=\"").skip(1).collect();
                assert!(heights.iter().sum::<u32>() >= height, "{down}");
            }
        }
    }

    fn numbers<'a>(svg: &'a str, name: &'a str) -> impl Iterator<Item = u32> + 'a {
        svg.split(name).skip(1).map(|rest| {
            let end = rest.find('"').unwrap();
            rest[..end].parse().unwrap()
        })
    }
}
