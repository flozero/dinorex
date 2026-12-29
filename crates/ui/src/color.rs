//! Colors as people see them: contrast, mixes, and the same hue made lighter or darker.

use gpui::{Hsla, Rgba, rgb};
use std::sync::LazyLock;

/// `0xRRGGBB` for the interface.
pub fn hue(value: u32) -> Hsla {
    rgb(value).into()
}

/// The other way. The opacity is lost.
pub fn hex(color: Hsla) -> u32 {
    let color = color.to_rgb();
    let byte = |part: f32| (part.clamp(0., 1.) * 255.).round() as u32;
    byte(color.r) << 16 | byte(color.g) << 8 | byte(color.b)
}

/// WCAG contrast ratio, from 1 to 21.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Whether white text is easier to read on it than black text.
pub fn is_dark(color: Hsla) -> bool {
    luminance(color) < 0.18
}

fn luminance(color: Hsla) -> f32 {
    luminance_of(hex(color))
}

fn luminance_of(value: u32) -> f32 {
    let [r, g, b] = linear(value);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// The light of red, green and blue. Terminals ask for each piece of text: it is worked out once.
fn linear(value: u32) -> [f32; 3] {
    static LIGHT: LazyLock<[f32; 256]> = LazyLock::new(|| {
        std::array::from_fn(|byte| {
            let part = byte as f32 / 255.;
            if part <= 0.04045 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        })
    });
    let [_, r, g, b] = value.to_be_bytes();
    [r, g, b].map(|byte| LIGHT[usize::from(byte)])
}

fn gamma(part: f32) -> f32 {
    if part <= 0.0031308 {
        part * 12.92
    } else {
        1.055 * part.powf(1. / 2.4) - 0.055
    }
}

/// The color, made lighter or darker until it has this contrast on `background`. Its hue stays.
pub fn readable(color: Hsla, background: Hsla, ratio: f32) -> Hsla {
    if contrast(color, background) >= ratio {
        return color;
    }
    let end = if is_dark(background) { 1. } else { 0. };
    // Between a lightness that is not enough and one that is.
    let (mut short, mut enough) = (color.l, end);
    for _ in 0..12 {
        let middle = (short + enough) / 2.;
        if contrast(Hsla { l: middle, ..color }, background) >= ratio {
            enough = middle;
        } else {
            short = middle;
        }
    }
    Hsla { l: enough, ..color }
}

/// The same for `0xRRGGBB`, fast for a color that is already right.
pub fn readable_hex(color: u32, background: u32, ratio: f32) -> u32 {
    let (a, b) = (luminance_of(color), luminance_of(background));
    if (a.max(b) + 0.05) >= ratio * (a.min(b) + 0.05) {
        return color;
    }
    hex(readable(hue(color), hue(background), ratio))
}

/// From `from` (0) to `to` (1), channel by channel.
pub fn mix(from: Hsla, to: Hsla, part: f32) -> Hsla {
    let (from, to) = (from.to_rgb(), to.to_rgb());
    let channel = |from: f32, to: f32| from + (to - from) * part;
    let mixed = Rgba {
        r: channel(from.r, to.r),
        g: channel(from.g, to.g),
        b: channel(from.b, to.b),
        a: channel(from.a, to.a),
    };
    mixed.into()
}

/// The one that is easier to read on `background`.
pub fn most_readable(background: Hsla, candidates: [Hsla; 2]) -> Hsla {
    let [first, second] = candidates;
    if contrast(background, first) >= contrast(background, second) {
        first
    } else {
        second
    }
}

/// A color where the same distance looks as different everywhere (OKLab, by Björn Ottosson).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen([f32; 3]);

impl Seen {
    pub fn new(value: u32) -> Self {
        let [r, g, b] = linear(value);
        let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        Seen([
            0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            0.025_904_038 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        ])
    }

    pub fn hex(self) -> u32 {
        let [lightness, a, b] = self.0;
        let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
        let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        let channels = [
            4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
            -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
            -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
        ];
        channels.iter().fold(0, |value, channel| {
            let byte = (gamma(*channel).clamp(0., 1.) * 255.).round() as u32;
            value << 8 | byte
        })
    }

    /// From this one (0) to the other (1).
    pub fn toward(self, other: Self, part: f32) -> Self {
        let mix = |index: usize| self.0[index] + (other.0[index] - self.0[index]) * part;
        Seen([mix(0), mix(1), mix(2)])
    }

    /// To compare: the square of the distance.
    pub fn distance(self, other: Self) -> f32 {
        let square = |index: usize| (self.0[index] - other.0[index]).powi(2);
        square(0) + square(1) + square(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{black, white};

    #[test]
    fn contrast_goes_from_1_to_21() {
        assert!((contrast(black(), white()) - 21.).abs() < 0.01);
        assert!((contrast(white(), white()) - 1.).abs() < 0.01);
    }

    #[test]
    fn a_color_becomes_readable_and_keeps_its_hue() {
        for background in [0x0d1117, 0xffffff, 0xfdf6e3, 0x282a36, 0x808080] {
            for color in [0x00008b, 0xffff00, 0x484f58, 0x2f81f7, 0xeee8d5] {
                let (background, color) = (hue(background), hue(color));
                let changed = readable(color, background, 4.5);
                assert!(contrast(changed, background) >= 4.49, "{changed:?}");
                assert_eq!((changed.h, changed.s), (color.h, color.s));
            }
        }
    }

    #[test]
    fn a_readable_color_does_not_change_and_another_changes_little() {
        let background = hue(0x0d1117);
        assert_eq!(readable(hue(0xe6edf3), background, 4.5), hue(0xe6edf3));
        let changed = readable(hue(0x484f58), background, 3.);
        assert!(contrast(changed, background) < 3.05);
    }

    #[test]
    fn colors_come_back_the_same() {
        for value in [0x000000, 0xffffff, 0x2f81f7, 0xff7b72, 0x123456] {
            assert_eq!(hex(hue(value)), value);
            assert_eq!(Seen::new(value).hex(), value);
        }
    }

    #[test]
    fn distances_are_as_seen() {
        let red = Seen::new(0xff0000);
        let near = red.distance(Seen::new(0xd01010));
        assert!(near < red.distance(Seen::new(0x00ff00)));
    }
}
