//! QR codes: a text as black and white squares, for the camera of a phone.
//!
//! Only what a link needs of the standard (ISO 18004): bytes, and the correction level M, which
//! survives 15 % of damage.

use gpui::{Bounds, IntoElement, Pixels, Styled, black, canvas, fill, point, px, size, white};

/// For each version: how many correction bytes a block has, and how many blocks there are.
const CORRECTION: [(usize, usize); 20] = [
    (10, 1),
    (16, 1),
    (26, 1),
    (18, 2),
    (24, 2),
    (16, 4),
    (18, 4),
    (22, 4),
    (22, 5),
    (26, 5),
    (30, 5),
    (22, 8),
    (22, 9),
    (24, 9),
    (24, 10),
    (28, 10),
    (28, 11),
    (26, 13),
    (26, 14),
    (26, 16),
];
/// The white border that a camera needs, in squares.
const QUIET: usize = 4;

/// The squares of a code. It never shows its text in a log.
#[derive(Clone)]
pub struct QrCode {
    side: usize,
    is_dark: Vec<bool>,
    /// Squares that are always the same: the text goes around them.
    is_fixed: Vec<bool>,
}

impl QrCode {
    /// `None` when the text is longer than 666 bytes.
    pub fn new(text: &str) -> Option<Self> {
        let versions = 1..=CORRECTION.len();
        let mut versions =
            versions.filter(|version| header(*version) + text.len() <= room(*version));
        let version = versions.next()?;
        let side = version * 4 + 17;
        let mut code = Self {
            side,
            is_dark: vec![false; side * side],
            is_fixed: vec![false; side * side],
        };
        code.draw_patterns(version);
        code.draw_data(&with_correction(&data(text, version), version));
        Some(code)
    }

    fn is_dark(&self, x: usize, y: usize) -> bool {
        self.is_dark[y * self.side + x]
    }

    fn fix(&mut self, x: usize, y: usize, is_dark: bool) {
        self.is_dark[y * self.side + x] = is_dark;
        self.is_fixed[y * self.side + x] = true;
    }

    fn draw_patterns(&mut self, version: usize) {
        let last = self.side - 1;
        for at in 0..self.side {
            self.fix(at, 6, at % 2 == 0);
            self.fix(6, at, at % 2 == 0);
        }
        // The three large squares in the corners.
        for (x, y) in [(3, 3), (last - 3, 3), (3, last - 3)] {
            self.draw_rings(x, y, 4, &[2, 4]);
        }
        let places = small_squares(version);
        for (row, y) in places.iter().enumerate() {
            for (column, x) in places.iter().enumerate() {
                let end = places.len() - 1;
                let is_corner = [(0, 0), (0, end), (end, 0)].contains(&(row, column));
                if !is_corner {
                    self.draw_rings(*x, *y, 2, &[1]);
                }
            }
        }
        self.draw_format();
        if version >= 7 {
            let bits = (version << 12) | remainder(version, 12, 0x1f25);
            for bit in 0..18 {
                let (long, short) = (last - 10 + bit % 3, bit / 3);
                self.fix(long, short, bits >> bit & 1 == 1);
                self.fix(short, long, bits >> bit & 1 == 1);
            }
        }
    }

    /// A square around this place, dark but for the rings at these distances.
    fn draw_rings(&mut self, x: usize, y: usize, reach: usize, white: &[usize]) {
        let last = self.side - 1;
        let around = |at: usize| at.saturating_sub(reach)..=(at + reach).min(last);
        for row in around(y) {
            for column in around(x) {
                let distance = row.abs_diff(y).max(column.abs_diff(x));
                self.fix(column, row, !white.contains(&distance));
            }
        }
    }

    /// Says the correction level, M, and the mask, 0.
    fn draw_format(&mut self) {
        let bits = remainder(0, 10, 0x537) ^ 0x5412;
        let last = self.side - 1;
        let is_dark = |bit: usize| bits >> bit & 1 == 1;
        for bit in 0..15 {
            let first = match bit {
                0..=5 => (8, bit),
                6 | 7 => (8, bit + 1),
                8 => (7, 8),
                _ => (14 - bit, 8),
            };
            let second = match bit {
                0..=7 => (last - bit, 8),
                _ => (8, last - 14 + bit),
            };
            self.fix(first.0, first.1, is_dark(bit));
            self.fix(second.0, second.1, is_dark(bit));
        }
        self.fix(8, last - 7, true);
    }

    /// Up and down in columns of two, from the right. A mask changes every other square, so that
    /// there are no large areas. The standard takes the best of eight masks, but a camera reads
    /// them all.
    fn draw_data(&mut self, data: &[u8]) {
        let mut bits = data
            .iter()
            .flat_map(|byte| (0..8).rev().map(move |bit| byte >> bit & 1 == 1));
        // The column 6 is a pattern: the pairs jump over it.
        let rights = (1..self.side).rev().step_by(2);
        let rights = rights.map(|right| if right <= 6 { right - 1 } else { right });
        for (pair, right) in rights.enumerate() {
            for step in 0..self.side {
                let y = if pair % 2 == 0 {
                    self.side - 1 - step
                } else {
                    step
                };
                for x in [right, right - 1] {
                    if !self.is_fixed[y * self.side + x] {
                        let bit = bits.next().unwrap_or(false);
                        self.is_dark[y * self.side + x] = bit ^ ((x + y) % 2 == 0);
                    }
                }
            }
        }
    }

    /// The code in a white square this wide.
    pub fn view(&self, width: Pixels) -> impl IntoElement + use<> {
        let code = self.clone();
        let paint =
            move |bounds: Bounds<Pixels>, _, window: &mut gpui::Window, _: &mut gpui::App| {
                window.paint_quad(fill(bounds, white()));
                // Whole pixels, or thin lines show between the squares.
                let scale = window.scale_factor();
                let squares = (code.side + QUIET * 2) as f32;
                let square = px((f32::from(width) * scale / squares).floor() / scale);
                let start = (width - square * code.side as f32) / 2.;
                for index in 0..code.is_dark.len() {
                    let (x, y) = (index % code.side, index / code.side);
                    if code.is_dark(x, y) {
                        let at = point(start + square * x as f32, start + square * y as f32);
                        let square = Bounds::new(bounds.origin + at, size(square, square));
                        window.paint_quad(fill(square, black()));
                    }
                }
            };
        canvas(|_, _, _| {}, paint).size(width)
    }
}

/// The rest of a division of polynomials, that a camera uses to check a number.
fn remainder(number: usize, bits: usize, divisor: usize) -> usize {
    (0..bits).fold(number, |rest, _| {
        (rest << 1) ^ ((rest >> (bits - 1)) * divisor)
    })
}

/// Where the small squares are, on both axes.
fn small_squares(version: usize) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let count = version / 7 + 2;
    let step = (version * 8 + count * 3 + 5) / (count * 4 - 4) * 2;
    let last = version * 4 + 10;
    let others = (0..count - 1).rev().map(|index| last - index * step);
    std::iter::once(6).chain(others).collect()
}

/// How many bytes a version has, the correction included.
fn bytes(version: usize) -> usize {
    let mut squares = (16 * version + 128) * version + 64;
    if version >= 2 {
        let count = version / 7 + 2;
        squares -= (25 * count - 10) * count - 55;
    }
    if version >= 7 {
        squares -= 36;
    }
    squares / 8
}

fn room(version: usize) -> usize {
    let (correction, blocks) = CORRECTION[version - 1];
    bytes(version) - correction * blocks
}

/// The bytes before the text: its kind and its length, in 12 or 20 bits.
fn header(version: usize) -> usize {
    if version < 10 { 2 } else { 3 }
}

fn data(text: &str, version: usize) -> Vec<u8> {
    let mut bits = vec![false, true, false, false];
    let mut push = |number: usize, count: usize| {
        bits.extend((0..count).rev().map(|bit| number >> bit & 1 == 1));
    };
    push(text.len(), if version < 10 { 8 } else { 16 });
    for byte in text.bytes() {
        push(byte.into(), 8);
    }
    push(0, 4);
    let bytes = bits.chunks(8);
    let bytes = bytes.map(|bits| bits.iter().fold(0, |byte, bit| byte << 1 | u8::from(*bit)));
    let filler = [0xec, 0x11].into_iter().cycle();
    bytes.chain(filler).take(room(version)).collect()
}

/// The data in blocks, each one with its correction, mixed so that a stain hurts all a little.
fn with_correction(data: &[u8], version: usize) -> Vec<u8> {
    let (correction, count) = CORRECTION[version - 1];
    let (length, longer) = (data.len() / count, data.len() % count);
    let mut rest = data;
    let blocks: Vec<_> = (0..count)
        .map(|index| {
            // The last ones have one byte more.
            let is_longer = index >= count - longer;
            let (block, after) = rest.split_at(length + usize::from(is_longer));
            rest = after;
            block
        })
        .collect();
    let divisor = divisor(correction);
    let corrections = blocks.iter().map(|block| correct(block, &divisor));
    let corrections: Vec<_> = corrections.collect();
    let data = (0..=length).flat_map(|at| blocks.iter().filter_map(move |block| block.get(at)));
    let after = (0..correction).flat_map(|at| corrections.iter().map(move |block| &block[at]));
    data.chain(after).copied().collect()
}

/// A product in the field of 256 elements of the standard.
fn multiply(a: u8, b: u8) -> u8 {
    (0..8).rev().fold(0, |product: u8, bit| {
        let doubled = (product << 1) ^ ((product >> 7) * 0x1d);
        doubled ^ ((b >> bit & 1) * a)
    })
}

fn divisor(degree: usize) -> Vec<u8> {
    let mut result = vec![0; degree];
    result[degree - 1] = 1;
    let mut root = 1;
    for _ in 0..degree {
        for at in 0..degree {
            let next = result.get(at + 1).copied().unwrap_or(0);
            result[at] = multiply(result[at], root) ^ next;
        }
        root = multiply(root, 2);
    }
    result
}

fn correct(block: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut rest = vec![0; divisor.len()];
    for byte in block {
        let factor = byte ^ rest.remove(0);
        rest.push(0);
        for (rest, coefficient) in rest.iter_mut().zip(divisor) {
            *rest ^= multiply(*coefficient, factor);
        }
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_longer_text_takes_a_larger_code() {
        let side = |length: usize| QrCode::new(&"a".repeat(length)).map(|code| code.side);
        assert_eq!(side(14), Some(21));
        assert_eq!(side(15), Some(25));
        assert_eq!(side(181), Some(57));
        assert_eq!(side(666), Some(97));
        assert_eq!(side(667), None);
    }

    /// `zbarimg` reads the codes of every version.
    #[test]
    #[ignore = "needs the zbarimg command"]
    fn a_camera_reads_them() {
        let folder = std::env::temp_dir().join(format!("dinorex-qr-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let longest = (1..=CORRECTION.len()).map(|version| room(version) - header(version));
        for length in longest {
            let text: String = "rex://pair?a=B-9_".chars().cycle().take(length).collect();
            let code = QrCode::new(&text).unwrap();
            let side = code.side + QUIET * 2;
            let mut image = format!("P1 {} {}\n", side * 4, side * 4);
            for index in 0..side * side * 16 {
                let (x, y) = (index % (side * 4) / 4, index / (side * 4) / 4);
                let inside = |at: usize| (QUIET..QUIET + code.side).contains(&at);
                let is_dark = inside(x) && inside(y) && code.is_dark(x - QUIET, y - QUIET);
                image.push(if is_dark { '1' } else { '0' });
                image.push(if index % 32 == 31 { '\n' } else { ' ' });
            }
            let file = folder.join("code.pbm");
            std::fs::write(&file, image).unwrap();
            let read = std::process::Command::new("zbarimg")
                .args(["--quiet", "--raw", "--nodbus"])
                .arg(&file)
                .output();
            let read = read.unwrap();
            assert_eq!(String::from_utf8_lossy(&read.stdout).trim_end(), text);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
