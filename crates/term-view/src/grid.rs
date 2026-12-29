//! From cells to places in the window and back.

use std::ops::Range;

use dinorex_term::{Position, Scroll};
use gpui::{Bounds, Pixels, Point, Size, point, size};
use rex_client::TermSize;

use crate::cell::CellMetrics;

/// The grid in the window. Its corner is on a device pixel, and so is every cell.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grid {
    pub metrics: CellMetrics,
    /// The top left of the first cell, in device pixels.
    origin: Point<f32>,
    pub columns: u16,
    pub rows: u16,
    /// How much of the first line is above the grid, in device pixels.
    shift: f32,
}

/// The space around the cells.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Padding {
    pub sides: Pixels,
    pub top: Pixels,
    pub bottom: Pixels,
}

impl Grid {
    pub fn new(bounds: Bounds<Pixels>, padding: Padding, metrics: CellMetrics) -> Self {
        let device = |length: Pixels| length.as_f32() * metrics.scale;
        let fit = |length: Pixels, cell: f32| {
            // A cell that misses by a rounding error is there.
            let count = (device(length) + 0.01) / cell;
            count.floor().clamp(1.0, f32::from(u16::MAX)) as u16
        };
        let width = bounds.size.width - padding.sides * 2.0;
        let height = bounds.size.height - padding.top - padding.bottom;
        Grid {
            metrics,
            origin: point(
                device(bounds.origin.x + padding.sides).round(),
                device(bounds.origin.y + padding.top).round(),
            ),
            columns: fit(width, metrics.width),
            rows: fit(height, metrics.height),
            shift: 0.0,
        }
    }

    pub fn scrolled(mut self, scroll: Scroll) -> Self {
        self.shift = (scroll.shift() * self.metrics.height).round();
        self
    }

    pub fn term_size(&self) -> TermSize {
        TermSize {
            columns: self.columns,
            rows: self.rows,
            cell_width_px: self.metrics.width as u16,
            cell_height_px: self.metrics.height as u16,
        }
    }

    /// Everything the cells cover.
    pub fn bounds(&self) -> Bounds<Pixels> {
        let origin = self.origin.map(|value| self.metrics.px(value));
        Bounds {
            origin,
            size: self.size(f32::from(self.columns), f32::from(self.rows)),
        }
    }

    /// The top left of a cell. The row is a line of the frame.
    pub fn cell(&self, column: u16, row: i32) -> Point<Pixels> {
        self.place(f32::from(column), row as f32)
    }

    pub fn cells(&self, columns: &Range<u16>, row: i32) -> Bounds<Pixels> {
        let count = columns.end.saturating_sub(columns.start);
        Bounds {
            origin: self.cell(columns.start, row),
            size: self.size(f32::from(count), 1.0),
        }
    }

    /// A place in cells, with fractions.
    pub fn place(&self, x: f32, y: f32) -> Point<Pixels> {
        let metrics = &self.metrics;
        point(
            metrics.px(self.origin.x + x * metrics.width),
            metrics.px(self.origin.y + y * metrics.height - self.shift),
        )
    }

    pub fn size(&self, columns: f32, rows: f32) -> Size<Pixels> {
        let metrics = &self.metrics;
        size(
            metrics.px(columns * metrics.width),
            metrics.px(rows * metrics.height),
        )
    }

    /// Where the pointer is, in cells of what is on screen.
    pub fn position(&self, pointer: Point<Pixels>) -> Position {
        let from = self.bounds().origin;
        let cell = self.size(1.0, 1.0);
        Position {
            x: f64::from((pointer.x - from.x) / cell.width),
            y: f64::from((pointer.y - from.y) / cell.height),
        }
    }

    pub fn row_height(&self) -> Pixels {
        self.metrics.px(self.metrics.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    fn metrics(scale: f32, width: f32, height: f32) -> CellMetrics {
        CellMetrics {
            scale,
            width,
            height,
            advance: width,
            inset: 0.0,
            baseline: height - 4.0,
            underline: height - 2.0,
            strike: height / 2.0,
            line: 1.0,
        }
    }

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(x), px(y)),
            size: size(px(width), px(height)),
        }
    }

    #[test]
    fn whole_cells_fill_the_space() {
        let grid = Grid::new(
            bounds(0.0, 0.0, 660.0, 420.0),
            Padding {
                sides: px(10.0),
                top: px(0.0),
                bottom: px(6.0),
            },
            metrics(1.0, 8.0, 17.0),
        );
        assert_eq!((grid.columns, grid.rows), (80, 24));
    }

    #[test]
    fn a_tiny_pane_still_has_a_cell() {
        let grid = Grid::new(
            bounds(0.0, 0.0, 1.0, 0.0),
            Padding::default(),
            metrics(1.0, 8.0, 17.0),
        );
        assert_eq!((grid.columns, grid.rows), (1, 1));
    }

    #[test]
    fn cells_are_on_device_pixels_at_every_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let grid = Grid::new(
                bounds(3.3, 7.7, 800.0, 600.0),
                Padding::default(),
                metrics(scale, 10.0, 21.0),
            );
            for column in [0, 1, 7, 63] {
                let device = grid.cell(column, 3).x.as_f32() * scale;
                assert!(
                    (device - device.round()).abs() < 0.001,
                    "{device} at {scale}"
                );
            }
        }
    }

    #[test]
    fn the_pointer_is_in_the_cell_it_shows() {
        let grid = Grid::new(
            bounds(5.0, 5.0, 800.0, 600.0),
            Padding::default(),
            metrics(1.0, 8.0, 16.0),
        );
        let at = grid.position(point(px(5.0 + 20.0), px(5.0 + 8.0)));
        assert_eq!((at.x, at.y), (2.5, 0.5));
    }
}
