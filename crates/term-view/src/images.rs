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

fn texture(pixels: &Pixels) -> Arc<RenderImage> {
    let mut bytes = pixels.rgba.clone();
    // The window wants blue first.
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(pixels.width, pixels.height, bytes);
    let frame = image::Frame::new(buffer.unwrap_or_default());
    Arc::new(RenderImage::new(vec![frame]))
}
