//! HERDR (dinorex): a drag of the app that goes on out of its window, from one window of the app
//! to another.
//!
//! The platform carries nothing but a picture: what is dragged stays with the app. Once the drag
//! has started, the window under the pointer gets [`MouseMoveEvent`] with the left button and then
//! [`MouseUpEvent`], as if the button had been pressed there, and [`MouseExitEvent`] when the
//! pointer leaves it. At the end the first window gets [`FileDropEvent::Ended`], after the release
//! if a window of the app got it.
//!
//! [`MouseMoveEvent`]: crate::MouseMoveEvent
//! [`MouseUpEvent`]: crate::MouseUpEvent
//! [`MouseExitEvent`]: crate::MouseExitEvent
//! [`FileDropEvent::Ended`]: crate::FileDropEvent::Ended

use crate::{Bounds, ExternalDragPayload, FileDragPaths, Pixels, Window};
#[cfg(feature = "render-to-image")]
use crate::Point;

/// What follows the pointer out of the window.
#[derive(Clone)]
pub struct DragPicture {
    /// Blue, green, red and alpha for each pixel, with the colors multiplied by alpha.
    pub pixels: Vec<u8>,
    /// In pixels of the picture.
    pub width: u32,
    /// In pixels of the picture.
    pub height: u32,
    /// Its place and size on the screen, from the pointer.
    pub bounds: Bounds<Pixels>,
}

impl Window {
    /// Hands the press that this window holds to the platform. False when it cannot do it: the
    /// window then goes on getting the moves of the pointer.
    pub fn start_window_drag(&self, picture: Option<DragPicture>) -> bool {
        self.platform_window.start_window_drag(picture)
    }

    /// The same with files, that other programs take too. They must be there already. A window of
    /// the app gets them as files from another program.
    pub fn start_file_drag(&self, files: FileDragPaths) -> bool {
        let files = ExternalDragPayload::Files(files);
        self.platform_window.can_start_external_drag()
            && self.platform_window.start_external_drag(&files)
    }

    /// For tests: the files of every drag that this window has started.
    #[cfg(any(test, feature = "test-support"))]
    pub fn dragged_files(&mut self) -> Vec<(std::path::PathBuf, bool)> {
        let window = self.platform_window.as_test();
        window.map(|window| window.external_drag_files()).unwrap_or_default()
    }

    /// A picture of a part of the last frame, with round corners. `from_pointer` is the place of
    /// its top left corner.
    #[cfg(feature = "render-to-image")]
    pub fn drag_picture(
        &self,
        part: Bounds<Pixels>,
        radius: Pixels,
        from_pointer: Point<Pixels>,
    ) -> anyhow::Result<DragPicture> {
        let frame = self.render_to_image()?;
        let scale = self.scale_factor();
        let pixel = |length: Pixels| (length.as_f32() * scale).round().max(0.) as u32;
        let left = pixel(part.left()).min(frame.width());
        let top = pixel(part.top()).min(frame.height());
        let width = pixel(part.size.width).min(frame.width() - left);
        let height = pixel(part.size.height).min(frame.height() - top);
        anyhow::ensure!(width > 0 && height > 0, "that part is out of the window");
        let radius = radius.as_f32() * scale;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let [red, green, blue, alpha] = frame.get_pixel(left + x, top + y).0;
                let share = inside(x, y, width, height, radius);
                let covered = |value: u8| (value as f32 * share).round() as u8;
                // The frame already has its colors multiplied by alpha.
                pixels.extend([blue, green, red, alpha].map(covered));
            }
        }
        Ok(DragPicture {
            pixels,
            width,
            height,
            bounds: Bounds::new(from_pointer, part.size),
        })
    }
}

/// How much of a pixel is inside of a rectangle with round corners.
#[cfg(feature = "render-to-image")]
fn inside(x: u32, y: u32, width: u32, height: u32, radius: f32) -> f32 {
    let past = |at: u32, length: u32| {
        let middle = at as f32 + 0.5;
        (radius - middle).max(middle - (length as f32 - radius)).max(0.)
    };
    let distance = past(x, width).hypot(past(y, height));
    (radius - distance + 0.5).clamp(0., 1.)
}
