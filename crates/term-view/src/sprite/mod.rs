//! Characters drawn as shapes: lines, blocks, braille and Powerline.
//!
//! The ones of a font rarely fill the cell, so tables get gaps and blocks get seams. A shape is
//! made for the exact size of a cell in device pixels, as an SVG that the window keeps as a mask.

mod blocks;
mod lines;
mod powerline;
mod wedges;

use std::fmt::Write;
use std::rc::Rc;

use dinorex_term::Underline;
use gpui::SharedString;

/// The size of a cell in device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpriteCell {
    pub width: u32,
    pub height: u32,
    /// The thickness of a light line.
    pub line: u32,
}

/// A mask as large as a cell.
#[derive(Clone, Debug)]
pub struct Shape {
    /// The window keeps the painted mask under this name.
    pub name: SharedString,
    pub svg: Rc<str>,
}

impl Shape {
    /// `None` when this text comes from a font.
    pub fn of_text(text: &str, cell: SpriteCell) -> Option<Self> {
        let mut characters = text.chars();
        let (Some(character), None) = (characters.next(), characters.next()) else {
            return None;
        };
        let svg = svg(character, cell)?;
        Some(Self::new(&format!("{:x}", character as u32), cell, svg))
    }

    /// One cell of a line under text. `None` for a plain one.
    pub fn underline(kind: Underline, cell: SpriteCell, top: u32) -> Option<Self> {
        let svg = underline(kind, cell, top)?;
        Some(Self::new(&format!("{kind:?}-{top}"), cell, svg))
    }

    fn new(name: &str, cell: SpriteCell, svg: String) -> Self {
        let (width, height, line) = (cell.width, cell.height, cell.line);
        Shape {
            name: format!("terminal/{name}-{width}x{height}-{line}.svg").into(),
            svg: svg.into(),
        }
    }
}

/// The shape of a character. `None` if it comes from a font.
fn svg(character: char, cell: SpriteCell) -> Option<String> {
    let mut canvas = Canvas::new(cell);
    let drawn = lines::draw(character, &mut canvas)
        || blocks::draw(character, &mut canvas)
        || wedges::draw(character, &mut canvas)
        || powerline::draw(character, &mut canvas);
    drawn.then(|| canvas.finish())
}

/// `top` is where the line starts. Every kind joins with the next cell.
fn underline(kind: Underline, cell: SpriteCell, top: u32) -> Option<String> {
    let mut canvas = Canvas::new(cell);
    let (width, line, top) = (canvas.width, cell.line as i32, top as i32);
    match kind {
        Underline::Curly => {
            // One wave for each cell, in the space that is left under the text.
            let bottom = canvas.height as f32 - line as f32 / 2.0;
            let height = (width as f32 / 4.0).max(2.0);
            let middle = bottom - height / 2.0;
            let (quarter, half) = (width as f32 / 4.0, width as f32 / 2.0);
            let (crest, trough) = (middle - height, middle + height);
            canvas.stroke_path(&format!(
                "M0 {middle}Q{quarter} {crest} {half} {middle}Q{} {trough} {width} {middle}",
                half + quarter
            ));
        }
        Underline::Dotted => {
            let dots = (width / (line * 2)).max(1);
            for index in 0..dots {
                let x = width * index / dots;
                canvas.rect(x, top, x + line, top + line);
            }
        }
        Underline::Dashed => {
            let gap = (width / 3).max(1);
            canvas.rect(0, top, (width - gap) / 2, top + line);
            canvas.rect((width - gap) / 2 + gap, top, width, top + line);
        }
        _ => return None,
    }
    Some(canvas.finish())
}

struct Canvas {
    cell: SpriteCell,
    width: i32,
    height: i32,
    shapes: String,
}

type Place = (f32, f32);

impl Canvas {
    fn new(cell: SpriteCell) -> Self {
        Canvas {
            cell,
            width: cell.width as i32,
            height: cell.height as i32,
            shapes: String::new(),
        }
    }

    fn finish(self) -> String {
        let (width, height) = (self.width, self.height);
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">{}</svg>"#,
            self.shapes
        )
    }

    /// Fills from one corner to the other, in pixels.
    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        self.shade(x0, y0, x1, y1, 1.0);
    }

    fn shade(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, opacity: f32) {
        if x1 > x0 && y1 > y0 {
            let (width, height) = (x1 - x0, y1 - y0);
            self.push(format_args!(
                r#"<rect x="{x0}" y="{y0}" width="{width}" height="{height}" opacity="{opacity}"/>"#
            ));
        }
    }

    /// Fills a shape whose corners are parts of the cell, from 0 to 1.
    fn polygon(&mut self, corners: &[Place], opacity: f32) {
        let path = self.path(corners);
        self.push(format_args!(r#"<path d="{path}Z" opacity="{opacity}"/>"#));
    }

    /// Draws a light line through places that are parts of the cell. It goes a little past the
    /// ends, so that it meets the one of the next cell.
    fn stroke(&mut self, places: &[Place]) {
        let path = self.path(places);
        self.stroke_path(&path);
    }

    /// The same with an SVG path in pixels.
    fn stroke_path(&mut self, path: &str) {
        let line = self.cell.line;
        self.push(format_args!(
            r#"<path d="{path}" fill="none" stroke="black" stroke-width="{line}" stroke-linecap="square"/>"#
        ));
    }

    fn path(&self, places: &[Place]) -> String {
        let mut path = String::new();
        for (index, (x, y)) in places.iter().enumerate() {
            let command = if index == 0 { 'M' } else { 'L' };
            let (x, y) = (x * self.width as f32, y * self.height as f32);
            let _ = write!(path, "{command}{x} {y}");
        }
        path
    }

    fn push(&mut self, shape: std::fmt::Arguments) {
        let _ = self.shapes.write_fmt(shape);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: SpriteCell = SpriteCell {
        width: 8,
        height: 17,
        line: 1,
    };

    #[test]
    fn whole_ranges_are_drawn() {
        let ranges = [
            '\u{2500}'..='\u{259F}',
            '\u{2800}'..='\u{28FF}',
            '\u{E0B0}'..='\u{E0BF}',
            '\u{1FB00}'..='\u{1FB92}',
            '\u{1FB94}'..='\u{1FBAE}',
        ];
        for character in ranges.into_iter().flatten() {
            assert!(svg(character, CELL).is_some(), "{character:?}");
        }
    }

    #[test]
    fn other_text_comes_from_a_font() {
        for text in ["a", " ", "", "é", "漢", "──", "\u{E0A0}", "\u{F120}", "😀"] {
            assert!(Shape::of_text(text, CELL).is_none(), "{text:?}");
        }
    }

    #[test]
    fn a_full_block_covers_the_cell() {
        let svg = svg('█', CELL).unwrap();
        assert!(svg.contains(r#"<rect x="0" y="0" width="8" height="17" opacity="1"/>"#));
    }
}
