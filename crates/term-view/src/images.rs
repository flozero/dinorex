//! The images of a terminal, as textures of the window.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use dinorex_term::{Frame, Image, Pixels};
use gpui::{AppContext, Context, RenderImage, Task, Window};

use crate::view::TerminalView;

/// The textures on screen. They are made in the background: a large image takes longer than a
/// frame of the window.
#[derive(Default)]
pub struct ImageCache {
    /// By generation.
    pub ready: HashMap<u64, Texture>,
    /// One at a time for each image, by its number.
    making: HashMap<u32, Task<()>>,
}

pub struct Texture {
    /// The number of its image, and the size of its pixels.
    of: (u32, u32, u32),
    data: Arc<RenderImage>,
}

fn identity(image: &Image) -> (u32, u32, u32) {
    (image.id, image.pixels.width, image.pixels.height)
}

impl ImageCache {
    /// The textures of a frame, in its order. While a new one is made, an animation keeps the one
    /// before, and another image has none. The textures of images that are gone are released.
    pub fn textures(
        &mut self,
        frame: &Frame,
        window: &mut Window,
        cx: &mut Context<TerminalView>,
    ) -> Vec<Option<Arc<RenderImage>>> {
        let mut used = HashSet::new();
        let mut textures = Vec::new();
        for image in frame.images.iter() {
            let mut generation = Some(image.pixels.generation);
            if !self.ready.contains_key(&image.pixels.generation) {
                self.make(image, cx);
                let same = self
                    .ready
                    .iter()
                    .filter(|(_, texture)| texture.of == identity(image));
                generation = same.map(|(generation, _)| *generation).max();
            }
            used.extend(generation);
            let texture = generation.map(|generation| self.ready[&generation].data.clone());
            textures.push(texture);
        }
        let gone = self
            .ready
            .extract_if(|generation, _| !used.contains(generation));
        release(gone.map(|(_, texture)| texture), window);
        textures
    }

    fn make(&mut self, image: &Image, cx: &mut Context<TerminalView>) {
        if self.making.contains_key(&image.id) {
            return;
        }
        let (of, pixels) = (identity(image), image.pixels.clone());
        let generation = pixels.generation;
        let made = cx.background_spawn(async move { texture(&pixels) });
        let task = cx.spawn(async move |view, cx| {
            let data = made.await;
            let _ = view.update(cx, |view, cx| {
                view.images.making.remove(&of.0);
                view.images.ready.insert(generation, Texture { of, data });
                cx.notify();
            });
        });
        self.making.insert(image.id, task);
    }

    pub fn clear(&mut self, window: &mut Window) {
        self.making.clear();
        release(self.ready.drain().map(|(_, texture)| texture), window);
    }
}

fn release(textures: impl Iterator<Item = Texture>, window: &mut Window) {
    for texture in textures {
        if let Err(error) = window.drop_image(texture.data) {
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
