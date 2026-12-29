//! The Kitty images on screen.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use ghostty_vt::Terminal;
use ghostty_vt::kitty::graphics::{Graphics, Image as RawImage, ImageFormat};
use ghostty_vt::render::{ImageIterator, ImagePlacement, Snapshot};

pub use ghostty_vt::render::ImageLayer;

use crate::Result;

/// A part of an image to draw. The images of a frame are in drawing order.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    /// The number the program gave it.
    pub id: u32,
    pub pixels: Arc<Pixels>,
    pub layer: ImageLayer,
    /// Where to draw it, in cells from the top left of the first line of the frame. It can stick
    /// out on every side: clip it to the grid.
    pub bounds: ImageBounds,
    /// The part of the pixels to draw there.
    pub source: SourceRect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

pub struct Pixels {
    /// Another number for other pixels, also for each frame of an animation: keep textures by it.
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    /// 4 bytes for each pixel, alpha not applied to the colors.
    pub rgba: Vec<u8>,
}

impl PartialEq for Pixels {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation
    }
}

impl fmt::Debug for Pixels {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}x{}#{}", self.width, self.height, self.generation)
    }
}

pub(crate) struct ImageReader {
    iterator: ImageIterator,
    /// What the last frame showed, by generation.
    pixels: HashMap<u64, Arc<Pixels>>,
}

impl ImageReader {
    pub fn new() -> Result<Self> {
        Ok(ImageReader {
            iterator: ImageIterator::new()?,
            pixels: HashMap::new(),
        })
    }

    /// `cell` is the size of a cell in the pixels of the terminal.
    pub fn read(
        &mut self,
        terminal: &Terminal,
        snapshot: &Snapshot,
        cell: (u32, u32),
    ) -> Result<Arc<[Image]>> {
        let mut placements = Vec::new();
        let mut iteration = self.iterator.update(snapshot)?;
        while let Some(placement) = iteration.next() {
            placements.push(placement?);
        }
        placements.sort_by_key(|at| (at.layer, at.z, at.image_id));

        let before = std::mem::take(&mut self.pixels);
        if placements.is_empty() {
            return Ok(Arc::default());
        }
        let graphics = terminal.kitty_graphics()?;
        let mut images = Vec::new();
        for placement in placements {
            let generation = placement.image_generation;
            let known = self.pixels.get(&generation).or(before.get(&generation));
            let pixels = match known {
                Some(pixels) => pixels.clone(),
                None => match read_pixels(&graphics, &placement)? {
                    Some(pixels) => Arc::new(pixels),
                    None => continue,
                },
            };
            self.pixels.insert(generation, pixels.clone());
            images.push(place(&placement, pixels, cell));
        }
        Ok(images.into())
    }
}

fn place(at: &ImagePlacement, pixels: Arc<Pixels>, cell: (u32, u32)) -> Image {
    let (cell_width, cell_height) = (cell.0 as f32, cell.1 as f32);
    Image {
        id: at.image_id,
        pixels,
        layer: at.layer,
        bounds: ImageBounds {
            x: at.viewport_col as f32 + at.cell_offset_x as f32 / cell_width,
            y: at.viewport_row as f32 + at.cell_offset_y as f32 / cell_height,
            width: at.pixel_width as f32 / cell_width,
            height: at.pixel_height as f32 / cell_height,
        },
        source: SourceRect {
            x: at.source_x,
            y: at.source_y,
            width: at.source_width,
            height: at.source_height,
        },
    }
}

/// `None` while the pixels are still on their way.
fn read_pixels(graphics: &Graphics, placement: &ImagePlacement) -> Result<Option<Pixels>> {
    let Some(image) = graphics.image(placement.image_id) else {
        return Ok(None);
    };
    let (width, height) = (image.width()?, image.height()?);
    let Some(rgba) = to_rgba(&image)? else {
        return Ok(None);
    };
    if rgba.is_empty() || rgba.len() != width as usize * height as usize * 4 {
        return Ok(None);
    }
    Ok(Some(Pixels {
        generation: placement.image_generation,
        width,
        height,
        rgba,
    }))
}

fn to_rgba(image: &RawImage) -> Result<Option<Vec<u8>>> {
    let data = image.data()?;
    let mut rgba = Vec::with_capacity(image.width()? as usize * image.height()? as usize * 4);
    match image.format()? {
        ImageFormat::Rgba => rgba.extend_from_slice(data),
        ImageFormat::Rgb => {
            for [red, green, blue] in data.as_chunks().0 {
                rgba.extend([*red, *green, *blue, 255]);
            }
        }
        ImageFormat::GrayAlpha => {
            for [gray, alpha] in data.as_chunks().0 {
                rgba.extend([*gray, *gray, *gray, *alpha]);
            }
        }
        ImageFormat::Gray => {
            for gray in data {
                rgba.extend([*gray, *gray, *gray, 255]);
            }
        }
        _ => return Ok(None),
    }
    Ok(Some(rgba))
}
