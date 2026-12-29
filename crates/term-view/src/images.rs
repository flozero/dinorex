//! The images of a terminal, as textures of the window.

use std::collections::HashMap;
use std::sync::Arc;

use dinorex_term::{Frame, Pixels};
use gpui::{RenderImage, Window};

/// What is on screen, by generation.
#[derive(Default)]
pub struct ImageCache(HashMap<u64, Arc<RenderImage>>);

impl ImageCache {
    /// The textures of a frame, in its order. The ones of images that are gone are released.
    pub fn textures(&mut self, frame: &Frame, window: &mut Window) -> Vec<Arc<RenderImage>> {
        let mut before = std::mem::take(&mut self.0);
        let mut textures = Vec::new();
        for image in frame.images.iter() {
            let generation = image.pixels.generation;
            let known = before.remove(&generation);
            let texture = self
                .0
                .entry(generation)
                .or_insert_with(|| known.unwrap_or_else(|| texture(&image.pixels)));
            textures.push(texture.clone());
        }
        release(before, window);
        textures
    }

    pub fn clear(&mut self, window: &mut Window) {
        release(std::mem::take(&mut self.0), window);
    }
}

fn release(images: HashMap<u64, Arc<RenderImage>>, window: &mut Window) {
    for image in images.into_values() {
        if let Err(error) = window.drop_image(image) {
            log::debug!("an image was not released: {error}");
        }
    }
}

/// How many pixels a texture has around its image. The window mixes neighbor pixels: without
/// them, the edges would take the color of another texture.
pub const BORDER: u32 = 1;

fn texture(pixels: &Pixels) -> Arc<RenderImage> {
    let mut bytes = with_border(pixels);
    // The window wants blue first.
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let (width, height) = (pixels.width + 2 * BORDER, pixels.height + 2 * BORDER);
    let buffer = image::RgbaImage::from_raw(width, height, bytes);
    let frame = image::Frame::new(buffer.unwrap_or_default());
    Arc::new(RenderImage::new(vec![frame]))
}

/// Repeats the pixels of the edges once around the image.
fn with_border(pixels: &Pixels) -> Vec<u8> {
    let stride = pixels.width as usize * 4;
    if stride == 0 || pixels.height == 0 {
        return Vec::new();
    }
    let rows: Vec<&[u8]> = pixels.rgba.chunks_exact(stride).collect();
    let mut bytes = Vec::with_capacity((stride + 8) * (rows.len() + 2));
    let mut add = |row: &[u8]| {
        bytes.extend_from_slice(&row[..4]);
        bytes.extend_from_slice(row);
        bytes.extend_from_slice(&row[stride - 4..]);
    };
    add(rows[0]);
    for row in &rows {
        add(row);
    }
    add(rows[rows.len() - 1]);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_border_repeats_the_edges() {
        let (a, b) = ([1, 1, 1, 1], [2, 2, 2, 2]);
        let pixels = Pixels {
            generation: 1,
            width: 2,
            height: 1,
            rgba: [a, b].concat(),
        };
        let row = [a, a, b, b].concat();
        assert_eq!(
            with_border(&pixels),
            [row.clone(), row.clone(), row].concat()
        );
    }
}
