//! The separators of Powerline prompts, U+E0B0 to U+E0BF, and the two forks U+E0D2 and U+E0D4.

use super::Canvas;

const TOP_LEFT: (f32, f32) = (0.0, 0.0);
const TOP_RIGHT: (f32, f32) = (1.0, 0.0);
const BOTTOM_LEFT: (f32, f32) = (0.0, 1.0);
const BOTTOM_RIGHT: (f32, f32) = (1.0, 1.0);
const LEFT: (f32, f32) = (0.0, 0.5);
const RIGHT: (f32, f32) = (1.0, 0.5);

pub fn draw(character: char, canvas: &mut Canvas) -> bool {
    match character {
        '\u{E0B0}' => canvas.polygon(&[TOP_LEFT, RIGHT, BOTTOM_LEFT], 1.0),
        '\u{E0B1}' => canvas.stroke(&[TOP_LEFT, RIGHT, BOTTOM_LEFT]),
        '\u{E0B2}' => canvas.polygon(&[TOP_RIGHT, LEFT, BOTTOM_RIGHT], 1.0),
        '\u{E0B3}' => canvas.stroke(&[TOP_RIGHT, LEFT, BOTTOM_RIGHT]),
        '\u{E0B4}' => half_circle(canvas, false, true),
        '\u{E0B5}' => half_circle(canvas, false, false),
        '\u{E0B6}' => half_circle(canvas, true, true),
        '\u{E0B7}' => half_circle(canvas, true, false),
        '\u{E0B8}' => canvas.polygon(&[TOP_LEFT, BOTTOM_RIGHT, BOTTOM_LEFT], 1.0),
        '\u{E0BA}' => canvas.polygon(&[TOP_RIGHT, BOTTOM_RIGHT, BOTTOM_LEFT], 1.0),
        '\u{E0BC}' => canvas.polygon(&[TOP_LEFT, TOP_RIGHT, BOTTOM_LEFT], 1.0),
        '\u{E0BE}' => canvas.polygon(&[TOP_LEFT, TOP_RIGHT, BOTTOM_RIGHT], 1.0),
        '\u{E0B9}' | '\u{E0BF}' => canvas.stroke(&[TOP_LEFT, BOTTOM_RIGHT]),
        '\u{E0BB}' | '\u{E0BD}' => canvas.stroke(&[BOTTOM_LEFT, TOP_RIGHT]),
        '\u{E0D2}' => fork(canvas, |x| x),
        '\u{E0D4}' => fork(canvas, |x| 1.0 - x),
        _ => return false,
    }
    true
}

/// Its flat side is on the left, or on the right when `turned`.
fn half_circle(canvas: &mut Canvas, turned: bool, filled: bool) {
    let (width, height) = (canvas.width as f32, canvas.height as f32);
    // The curve stays inside the cell, so that an outline is not cut.
    let inset = if filled {
        0.0
    } else {
        canvas.cell.line as f32 / 2.0
    };
    let (flat, round, sweep) = if turned {
        (width, inset, 0)
    } else {
        (0.0, width - inset, 1)
    };
    let radius_x = (round - flat).abs();
    let radius_y = height / 2.0 - inset;
    let (top, bottom) = (inset, height - inset);
    let path = format!("M{flat} {top}A{radius_x} {radius_y} 0 0 {sweep} {flat} {bottom}");
    if filled {
        canvas.push(format_args!(r#"<path d="{path}Z"/>"#));
    } else {
        canvas.stroke_path(&path);
    }
}

/// Two solid parts with an arrow cut between them.
fn fork(canvas: &mut Canvas, turn: impl Fn(f32) -> f32) {
    let half_line = canvas.cell.line as f32 / canvas.height as f32 / 2.0;
    for (edge, middle) in [(0.0, 0.5 - half_line), (1.0, 0.5 + half_line)] {
        let corners = [(0.0, edge), (1.0, edge), (0.5, middle), (0.0, middle)];
        canvas.polygon(&corners.map(|(x, y)| (turn(x), y)), 1.0);
    }
}
