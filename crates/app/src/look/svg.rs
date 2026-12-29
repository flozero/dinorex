//! Draws an SVG that can come from anyone: it reads no other file, and it cannot ask for more
//! memory than there is. That would stop the whole app.

use super::read::{DECODED, decode};
use gpui::{RenderImage, SMOOTH_SVG_SCALE_FACTOR, SvgRenderer};
use std::iter::successors;
use std::sync::Arc;
use usvg::{Group, ImageKind, Node, Paint, Path, Pattern, Transform};

/// The longest side of the drawing. The first one is sharp on a large screen.
const SIDES: [f32; 3] = [2048., 1024., 512.];
const PIXEL: f64 = 4.;

/// The drawing, with the width and the height that it says it has.
pub fn draw(bytes: &[u8], renderer: SvgRenderer) -> Option<(Arc<RenderImage>, f32, f32)> {
    if asks_for_files(std::str::from_utf8(bytes).ok()?) {
        return None;
    }
    let svg = renderer.parse_svg(bytes).ok()?;
    let size = svg.tree().size();
    let mut scales = SIDES
        .map(|side| side / size.width().max(size.height()))
        .into_iter();
    let scale = scales.find(|scale| {
        let scale = f64::from(scale * SMOOTH_SVG_SCALE_FACTOR);
        let (width, height) = (f64::from(size.width()), f64::from(size.height()));
        let canvas = Canvas {
            width: width * scale,
            height: height * scale,
        };
        canvas.memory_of(svg.tree().root(), scale) <= DECODED as f64
    })?;
    let data = renderer.render_parsed(&svg, scale).ok()?;
    Some((data, size.width(), size.height()))
}

/// Whether an SVG has a link to anything outside of it: drawing it would read that.
fn asks_for_files(svg: &str) -> bool {
    svg.split("href").skip(1).any(|after| {
        let Some(value) = after.trim_start().strip_prefix('=') else {
            return false;
        };
        let value = value.trim_start().trim_start_matches(['"', '\'']);
        !value.starts_with('#') && !value.starts_with("data:")
    })
}

/// In pixels.
struct Canvas {
    width: f64,
    height: f64,
}

/// The most bytes that a drawing takes at one time, as `resvg` draws it: beside the canvas, there
/// is a picture for each layer that is open, for each step of a filter and for a pattern.
impl Canvas {
    fn memory_of(&self, group: &Group, scale: f64) -> f64 {
        let children = group.children().iter();
        let mut inside = children.fold(0., |most: f64, node| most.max(self.of_node(node, scale)));
        if !group.should_isolate() {
            return inside;
        }
        let steps = group.filters().iter();
        let steps: usize = steps.map(|filter| filter.primitives().len() + 2).sum();
        let mut layers = 1 + steps;
        for mask in successors(group.mask(), |mask| mask.mask()) {
            layers += 2;
            inside = inside.max(self.memory_of(mask.root(), scale));
        }
        for clip in successors(group.clip_path(), |clip| clip.clip_path()) {
            layers += 2;
            inside = inside.max(self.memory_of(clip.root(), scale));
        }
        // `resvg` cuts a layer at five times the canvas.
        let bounds = group.abs_layer_bounding_box();
        let width = (f64::from(bounds.width()) * scale + 4.).min(self.width * 5.);
        let height = (f64::from(bounds.height()) * scale + 4.).min(self.height * 5.);
        layers as f64 * width * height * PIXEL + inside
    }

    fn of_node(&self, node: &Node, scale: f64) -> f64 {
        match node {
            Node::Group(group) => self.memory_of(group, scale),
            Node::Text(text) => self.memory_of(text.flattened(), scale),
            Node::Path(path) => {
                let patterns = patterns(path);
                patterns.fold(0., |most: f64, pattern| {
                    most.max(self.of_pattern(pattern, path.abs_transform(), scale))
                })
            }
            Node::Image(image) => match image.kind() {
                ImageKind::SVG(tree) => {
                    let (x, y) = image.abs_transform().get_scale();
                    let layer = self.width * self.height * PIXEL;
                    layer + self.memory_of(tree.root(), scale * f64::from(x.max(y)))
                }
                ImageKind::JPEG(data)
                | ImageKind::PNG(data)
                | ImageKind::GIF(data)
                | ImageKind::WEBP(data) => match decode(data) {
                    Some(image) => {
                        let pixels = f64::from(image.width()) * f64::from(image.height());
                        pixels * PIXEL * 2.
                    }
                    None => f64::INFINITY,
                },
            },
        }
    }

    fn of_pattern(&self, pattern: &Pattern, path: Transform, scale: f64) -> f64 {
        let (x, y) = path.pre_concat(pattern.transform()).get_scale();
        let (x, y) = (f64::from(x) * scale, f64::from(y) * scale);
        let width = f64::from(pattern.rect().width()) * x;
        let height = f64::from(pattern.rect().height()) * y;
        width * height * PIXEL + self.memory_of(pattern.root(), x.max(y))
    }
}

fn patterns(path: &Path) -> impl Iterator<Item = &Pattern> {
    let fill = path.fill().map(|fill| fill.paint());
    let stroke = path.stroke().map(|stroke| stroke.paint());
    let paints = fill.into_iter().chain(stroke);
    paints.filter_map(|paint| match paint {
        Paint::Pattern(pattern) => Some(&**pattern),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;

    fn is_drawn(inside: &str) -> bool {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
             width=\"40\" height=\"20\">{inside}</svg>"
        );
        draw(svg.as_bytes(), SvgRenderer::new(Arc::new(()))).is_some()
    }

    #[test]
    fn an_svg_reads_no_other_file() {
        assert!(is_drawn(
            "<rect width=\"10\" height=\"10\" id=\"a\"/><use href=\"#a\"/>"
        ));
        for link in [
            "/dev/zero",
            "file:///etc/passwd",
            "../a.png",
            "&#47;dev/zero",
        ] {
            assert!(!is_drawn(&format!("<image href=\"{link}\"/>")), "{link}");
            assert!(
                !is_drawn(&format!("<image xlink:href = '{link}'/>")),
                "{link}"
            );
        }
    }

    #[test]
    fn a_picture_inside_cannot_be_huge() {
        let picture = |bytes: &[u8]| {
            let data = STANDARD.encode(bytes);
            format!("<image width=\"9\" height=\"9\" href=\"data:image/gif;base64,{data}\"/>")
        };
        assert!(is_drawn(&picture(&gif(1, 1))));
        assert!(!is_drawn(&picture(&gif(u16::MAX, u16::MAX))));
    }

    /// One dot, in a picture that says it has this size.
    fn gif(width: u16, height: u16) -> Vec<u8> {
        let ([w, x], [h, y]) = (width.to_le_bytes(), height.to_le_bytes());
        let screen = [w, x, h, y, 0x80, 0, 0, 0, 0, 0, 255, 255, 255];
        let frame = [0x2c, 0, 0, 0, 0, w, x, h, y, 0, 2, 2, 0x44, 1, 0, 0x3b];
        [b"GIF89a".as_slice(), &screen, &frame].concat()
    }

    #[test]
    fn a_pattern_cannot_be_huge() {
        let pattern = |side: &str, change: &str| {
            format!(
                "<pattern id=\"p\" width=\"{side}\" height=\"{side}\" patternUnits=\"userSpaceOnUse\" \
                 {change}><rect width=\"1\" height=\"1\"/></pattern>\
                 <rect width=\"40\" height=\"20\" fill=\"url(#p)\"/>"
            )
        };
        assert!(is_drawn(&pattern("4", "")));
        assert!(!is_drawn(&pattern("9000000", "")));
        assert!(!is_drawn(&pattern(
            "4",
            "patternTransform=\"scale(9000000)\""
        )));
    }

    #[test]
    fn layers_cannot_take_all_the_memory() {
        let nested = |count: usize| {
            let rect = "<rect x=\"-900\" y=\"-900\" width=\"9000\" height=\"9000\"/>";
            let (open, close) = ("<g opacity=\"0.9\">", "</g>");
            format!("{}{rect}{}", open.repeat(count), close.repeat(count))
        };
        assert!(is_drawn(&nested(1)));
        assert!(!is_drawn(&nested(300)));
    }
}
