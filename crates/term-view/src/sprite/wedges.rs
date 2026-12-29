//! Slanted shapes: triangles, and the wedges and diagonals of Symbols for Legacy Computing.

use super::{Canvas, Place};

/// U+1FB3C to U+1FB67, as in their Unicode names. Each one has a corner of the cell and two places
/// on its edges: it is the part of the cell on the side of that corner. A place is left, center or
/// right, then a third of the height counted from the top.
const WEDGES: &str = "\
    l3l2c3 l3l2r3 l3l1c3 l3l1r3 l3l0c3 r3l1c0 r3l1r0 r3l2c0 r3l2r0 r3l3c0 r3l2r1 \
    r3c3r2 r3l3r2 r3c3r1 r3l3r1 r3c3r0 l3c0r1 l3l0r1 l3c0r2 l3l0r2 l3c0r3 l3l1r2 \
    r0l2c3 r0l2r3 r0l1c3 r0l1r3 r0l0c3 l0l1c0 l0l1r0 l0l2c0 l0l2r0 l0l3c0 l0l2r1 \
    l0c3r2 l0l3r2 l0c3r1 l0l3r1 l0c3r0 r0c0r1 r0l0r1 r0c0r2 r0l0r2 r0c0r3 r0l1r2";

const CENTER: Place = (0.5, 0.5);
const TOP_LEFT: Place = (0.0, 0.0);
const TOP_RIGHT: Place = (1.0, 0.0);
const BOTTOM_LEFT: Place = (0.0, 1.0);
const BOTTOM_RIGHT: Place = (1.0, 1.0);
/// The four corners, in turn.
const CORNERS: [Place; 4] = [TOP_LEFT, TOP_RIGHT, BOTTOM_RIGHT, BOTTOM_LEFT];

pub fn draw(character: char, canvas: &mut Canvas) -> bool {
    let code = character as usize;
    match character {
        '◢' => canvas.polygon(&without(TOP_LEFT), 1.0),
        '◣' => canvas.polygon(&without(TOP_RIGHT), 1.0),
        '◤' => canvas.polygon(&without(BOTTOM_RIGHT), 1.0),
        '◥' => canvas.polygon(&without(BOTTOM_LEFT), 1.0),
        '\u{1FB3C}'..='\u{1FB67}' => canvas.polygon(&wedge(code - 0x1FB3C), 1.0),
        // Everything but the left, upper, right or lower quarter.
        '\u{1FB68}'..='\u{1FB6B}' => {
            // Left, top, right, bottom.
            let missing = code - 0x1FB68;
            (0..4)
                .filter(|side| *side != missing)
                .for_each(|side| quarter(canvas, side));
        }
        '\u{1FB6C}'..='\u{1FB6F}' => quarter(canvas, code - 0x1FB6C),
        '\u{1FB98}' => stripes(canvas, false),
        '\u{1FB99}' => stripes(canvas, true),
        '\u{1FB9A}' => [1, 3].into_iter().for_each(|side| quarter(canvas, side)),
        '\u{1FB9B}' => [0, 2].into_iter().for_each(|side| quarter(canvas, side)),
        '\u{1FB9C}' => canvas.polygon(&without(BOTTOM_RIGHT), 0.5),
        '\u{1FB9D}' => canvas.polygon(&without(BOTTOM_LEFT), 0.5),
        '\u{1FB9E}' => canvas.polygon(&without(TOP_LEFT), 0.5),
        '\u{1FB9F}' => canvas.polygon(&without(TOP_RIGHT), 0.5),
        '\u{1FBA0}'..='\u{1FBAE}' => diagonals(canvas, code - 0x1FBA0),
        _ => return false,
    }
    true
}

/// Half of the cell: the triangle of the three other corners.
fn without(corner: Place) -> Vec<Place> {
    CORNERS.into_iter().filter(|at| *at != corner).collect()
}

/// The triangle between a side and the center: left, top, right or bottom.
fn quarter(canvas: &mut Canvas, side: usize) {
    let (from, to) = (CORNERS[(side + 3) % 4], CORNERS[side]);
    canvas.polygon(&[from, to, CENTER], 1.0);
}

fn wedge(index: usize) -> Vec<Place> {
    let place = |at: usize| {
        let name = &WEDGES.as_bytes()[index * 7 + at..];
        let x = match name[0] {
            b'l' => 0.0,
            b'c' => 0.5,
            _ => 1.0,
        };
        (x, f32::from(name[1] - b'0') / 3.0)
    };
    let (corner, from, to) = (place(0), place(2), place(4));
    // Positive on one side of the line, negative on the other.
    let side = |at: Place| (to.0 - from.0) * (at.1 - from.1) - (to.1 - from.1) * (at.0 - from.0);
    let inside = |at: Place| side(at) * side(corner) > 0.0;
    let mut shape = Vec::new();
    for index in 0..4 {
        let (here, next) = (CORNERS[index], CORNERS[(index + 1) % 4]);
        if inside(here) {
            shape.push(here);
        }
        if side(here) * side(next) < 0.0 {
            let part = side(here) / (side(here) - side(next));
            let between = |a: f32, b: f32| a + (b - a) * part;
            shape.push((between(here.0, next.0), between(here.1, next.1)));
        } else if side(here) == 0.0 {
            shape.push(here);
        }
    }
    shape
}

/// Lines between the middles of the sides.
fn diagonals(canvas: &mut Canvas, index: usize) {
    const TOP: Place = (0.5, 0.0);
    const LEFT: Place = (0.0, 0.5);
    const RIGHT: Place = (1.0, 0.5);
    const BOTTOM: Place = (0.5, 1.0);
    const LINES: [[Place; 2]; 4] = [[TOP, LEFT], [TOP, RIGHT], [LEFT, BOTTOM], [RIGHT, BOTTOM]];
    /// The lines of each character, one bit each.
    const USED: [u8; 15] = [1, 2, 4, 8, 5, 10, 12, 3, 9, 6, 14, 13, 11, 7, 15];
    for (bit, line) in LINES.iter().enumerate() {
        if USED[index] & (1 << bit) != 0 {
            canvas.stroke(line);
        }
    }
}

fn stripes(canvas: &mut Canvas, rising: bool) {
    let step = canvas.width as f32 / canvas.height as f32 / 2.0;
    let count = (1.0 / step).round() as i32;
    for index in -count..=count {
        let start = index as f32 / count as f32;
        // One more height across the cell, so that each line enters the next cell.
        let (from, to) = (start, start + 1.0);
        let ends = if rising { [to, from] } else { [from, to] };
        canvas.stroke(&[(0.0, ends[0]), (1.0, ends[1])]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wedge_and_its_other_side_fill_the_cell() {
        let area = |shape: &[Place]| {
            let mut sum = 0.0;
            for (index, (x, y)) in shape.iter().enumerate() {
                let (next_x, next_y) = shape[(index + 1) % shape.len()];
                sum += x * next_y - next_x * y;
            }
            (sum / 2.0).abs()
        };
        assert_eq!(WEDGES.split(' ').count(), 44);
        // A triangle one third high and half wide, in the lower left corner.
        assert!((area(&wedge(0)) - 1.0 / 12.0).abs() < 1e-5);
        // Its other side comes 22 characters later.
        for index in 0..22 {
            let both = area(&wedge(index)) + area(&wedge(index + 22));
            assert!((both - 1.0).abs() < 1e-5, "{index}: {both}");
        }
    }
}
