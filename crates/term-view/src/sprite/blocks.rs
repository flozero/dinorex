//! Blocks and shades, braille, and the squares of Symbols for Legacy Computing.

use super::Canvas;

pub fn draw(character: char, canvas: &mut Canvas) -> bool {
    let code = character as i32;
    match character {
        '▀' => upper(canvas, 4),
        '▁'..='█' => lower(canvas, code - 0x2580),
        '▉'..='▏' => left(canvas, 0x2590 - code),
        '▐' => right(canvas, 4),
        '░' => shade(canvas, 0.25),
        '▒' => shade(canvas, 0.5),
        '▓' => shade(canvas, 0.75),
        '▔' => upper(canvas, 1),
        '▕' => right(canvas, 1),
        '▖'..='▟' => {
            // Upper left, upper right, lower left and lower right.
            const QUADRANTS: [u32; 10] = [4, 8, 1, 13, 9, 7, 11, 2, 6, 14];
            grid(canvas, 2, QUADRANTS[(code - 0x2596) as usize]);
        }
        '⏺' => record(canvas),
        '\u{2800}'..='\u{28FF}' => braille(canvas, code as u32 & 0xFF),
        '\u{1FB00}'..='\u{1FB3B}' => {
            // The empty one, the two halves and the full block have older codes.
            let index = code as u32 - 0x1FB00 + 1;
            let skipped = u32::from(index >= 21) + u32::from(index >= 41);
            grid(canvas, 3, index + skipped);
        }
        '\u{1FB70}'..='\u{1FB75}' => column(canvas, code - 0x1FB70 + 1),
        '\u{1FB76}'..='\u{1FB7B}' => row(canvas, code - 0x1FB76 + 1),
        '\u{1FB7C}' => {
            left(canvas, 1);
            lower(canvas, 1);
        }
        '\u{1FB7D}' => {
            left(canvas, 1);
            upper(canvas, 1);
        }
        '\u{1FB7E}' => {
            right(canvas, 1);
            upper(canvas, 1);
        }
        '\u{1FB7F}' => {
            right(canvas, 1);
            lower(canvas, 1);
        }
        '\u{1FB80}' => {
            upper(canvas, 1);
            lower(canvas, 1);
        }
        '\u{1FB81}' => [0, 2, 4, 7].into_iter().for_each(|at| row(canvas, at)),
        '\u{1FB82}' => upper(canvas, 2),
        '\u{1FB83}' => upper(canvas, 3),
        '\u{1FB84}'..='\u{1FB86}' => upper(canvas, code - 0x1FB84 + 5),
        '\u{1FB87}' => right(canvas, 2),
        '\u{1FB88}' => right(canvas, 3),
        '\u{1FB89}'..='\u{1FB8B}' => right(canvas, code - 0x1FB89 + 5),
        '\u{1FB8C}' => halves(canvas, [0.5, 0.0, 0.5, 0.0]),
        '\u{1FB8D}' => halves(canvas, [0.0, 0.5, 0.0, 0.5]),
        '\u{1FB8E}' => halves(canvas, [0.5, 0.5, 0.0, 0.0]),
        '\u{1FB8F}' => halves(canvas, [0.0, 0.0, 0.5, 0.5]),
        '\u{1FB90}' => shade(canvas, 0.5),
        '\u{1FB91}' => halves(canvas, [1.0, 1.0, 0.5, 0.5]),
        '\u{1FB92}' => halves(canvas, [0.5, 0.5, 1.0, 1.0]),
        '\u{1FB94}' => halves(canvas, [0.5, 1.0, 0.5, 1.0]),
        '\u{1FB95}' => checkers(canvas, 0),
        '\u{1FB96}' => checkers(canvas, 1),
        '\u{1FB97}' => {
            part(canvas, (0, 8), (2, 4));
            part(canvas, (0, 8), (6, 8));
        }
        _ => return false,
    }
    true
}

/// A part of a length, rounded so that neighbors share their edge.
fn cut(length: i32, part: i32, of: i32) -> i32 {
    (length * part * 2 + of) / (of * 2)
}

/// Fills from one eighth to another, across and down.
fn part(canvas: &mut Canvas, across: (i32, i32), down: (i32, i32)) {
    let x = |at| cut(canvas.width, at, 8);
    let y = |at| cut(canvas.height, at, 8);
    canvas.rect(x(across.0), y(down.0), x(across.1), y(down.1));
}

fn upper(canvas: &mut Canvas, eighths: i32) {
    part(canvas, (0, 8), (0, eighths));
}

fn lower(canvas: &mut Canvas, eighths: i32) {
    part(canvas, (0, 8), (8 - eighths, 8));
}

fn left(canvas: &mut Canvas, eighths: i32) {
    part(canvas, (0, eighths), (0, 8));
}

fn right(canvas: &mut Canvas, eighths: i32) {
    part(canvas, (8 - eighths, 8), (0, 8));
}

fn column(canvas: &mut Canvas, at: i32) {
    part(canvas, (at, at + 1), (0, 8));
}

fn row(canvas: &mut Canvas, at: i32) {
    part(canvas, (0, 8), (at, at + 1));
}

fn shade(canvas: &mut Canvas, opacity: f32) {
    canvas.shade(0, 0, canvas.width, canvas.height, opacity);
}

/// How dark each quarter is: upper left, upper right, lower left, lower right.
fn halves(canvas: &mut Canvas, [a, b, c, d]: [f32; 4]) {
    let (width, height) = (canvas.width, canvas.height);
    let (x, y) = (cut(width, 1, 2), cut(height, 1, 2));
    canvas.shade(0, 0, x, y, a);
    canvas.shade(x, 0, width, y, b);
    canvas.shade(0, y, x, height, c);
    canvas.shade(x, y, width, height, d);
}

/// Two columns of squares, one bit each, from left to right and then down.
fn grid(canvas: &mut Canvas, rows: i32, bits: u32) {
    for index in 0..rows * 2 {
        if bits & (1 << index) != 0 {
            let (column, row) = (index % 2, index / 2);
            let x = |at| cut(canvas.width, at, 2);
            let y = |at| cut(canvas.height, at, rows);
            canvas.rect(x(column), y(row), x(column + 1), y(row + 1));
        }
    }
}

fn checkers(canvas: &mut Canvas, first: i32) {
    let rows = (canvas.height * 4 / canvas.width).max(4) / 2 * 2;
    for row in 0..rows {
        for column in 0..4 {
            if (row + column) % 2 == first {
                let x = |at| cut(canvas.width, at, 4);
                let y = |at| cut(canvas.height, at, rows);
                canvas.rect(x(column), y(row), x(column + 1), y(row + 1));
            }
        }
    }
}

/// The dots keep the same distance from one cell to the next.
fn braille(canvas: &mut Canvas, bits: u32) {
    /// The column and the row of each bit.
    const DOTS: [(i32, i32); 8] = [
        (0, 0),
        (0, 1),
        (0, 2),
        (1, 0),
        (1, 1),
        (1, 2),
        (0, 3),
        (1, 3),
    ];
    let (width, height) = (canvas.width, canvas.height);
    let size = (width / 4).min(height / 8).max(1);
    for (bit, (column, row)) in DOTS.into_iter().enumerate() {
        if bits & (1 << bit) != 0 {
            let x = ((2 * column + 1) * width - 2 * size) / 4;
            let y = ((2 * row + 1) * height - 4 * size) / 8;
            canvas.rect(x, y, x + size, y + size);
        }
    }
}

/// The mark Claude Code puts before each step. Few fonts have it, except as an emoji.
fn record(canvas: &mut Canvas) {
    let (width, height) = (canvas.width as f32, canvas.height as f32);
    let radius = (width * 0.38).min(height * 0.3);
    let (x, y) = (width / 2.0, height / 2.0);
    canvas.push(format_args!(r#"<circle cx="{x}" cy="{y}" r="{radius}"/>"#));
}

#[cfg(test)]
mod tests {
    use super::super::{SpriteCell, svg};

    fn count(character: char) -> usize {
        let cell = SpriteCell {
            width: 9,
            height: 19,
            line: 1,
        };
        svg(character, cell).unwrap().matches("<rect").count()
    }

    #[test]
    fn braille_has_one_dot_for_each_bit() {
        for bits in 0u32..256 {
            let character = char::from_u32(0x2800 + bits).unwrap();
            assert_eq!(count(character), bits.count_ones() as usize);
        }
    }

    #[test]
    fn sextants_skip_the_ones_that_are_blocks() {
        assert_eq!(count('\u{1FB00}'), 1);
        assert_eq!(count('\u{1FB3B}'), 5);
        let total: usize = ('\u{1FB00}'..='\u{1FB3B}').map(count).sum();
        // Every combination of 6 squares, without the empty one, two halves and the full one.
        assert_eq!(total, 6 * 32 - 3 - 3 - 6);
    }

    #[test]
    fn an_eighth_and_its_rest_share_their_edge() {
        for height in 8..60 {
            for part in 0..=8 {
                let edge = super::cut(height, part, 8);
                assert!((0..=height).contains(&edge));
                let from_below = height - super::cut(height, 8 - part, 8);
                assert!((edge - from_below).abs() <= 1);
            }
        }
    }
}
