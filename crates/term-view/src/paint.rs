//! Paints a frame, from back to front.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use dinorex_term::{CursorShape, Frame, Image, ImageLayer, Underline};
use dinorex_ui::CursorTrail;
use gpui::{
    App, Bounds, ContentMask, Hsla, Pixels, RenderImage, ShapedLine, TextAlign,
    TransformationMatrix, Window, fill, outline, point, px, size,
};

use crate::cursor_trail;
use crate::grid::Grid;
use crate::images::BORDER;
use crate::row::{self, PlacedGlyph, PlacedSprite, RowDrawing, TextLine, TextLineKind};
use crate::selection::{self, Selection};
use crate::sprite::Shape;

/// The corners of a match, in points.
const MATCH_RADIUS: f32 = 3.0;

/// Everything the window needs to paint a frame.
pub struct Scene {
    pub frame: Arc<Frame>,
    pub grid: Grid,
    /// The drawing of each line of the frame.
    pub rows: Vec<Rc<RowDrawing>>,
    /// The pixels of each image of the frame.
    /// `None` for one that is not ready.
    pub images: Vec<Option<Arc<RenderImage>>>,
    /// `None` when it is the one the app paints behind.
    pub background: Option<Hsla>,
    /// The colors of the program in the space around the cells.
    pub around: Option<Hsla>,
    pub spreads: bool,
    pub selection: Selection,
    /// Painted on the selection just after a copy.
    pub flash: Option<Hsla>,
    pub matches: MatchColors,
    pub cursor: Option<SceneCursor>,
    /// How thick a bar or an underline is.
    pub cursor_line: Pixels,
    /// For round corners.
    pub cursor_radius: Option<Pixels>,
    /// False while text that blinks is hidden.
    pub blink_on: bool,
    /// The cells of the link under the pointer.
    pub link: Vec<(i32, Range<u16>)>,
    /// What an input method shows before it sends it.
    pub preedit: Option<Preedit>,
    pub foreground: Hsla,
    /// For what has its own colors: images and emoji. The others are already mixed.
    pub opacity: Option<f32>,
}

/// What the search found. Text on it that is not the current match is `foreground`.
#[derive(Clone, Copy)]
pub struct MatchColors {
    pub current: Hsla,
    pub on_current: Hsla,
    pub other: Hsla,
    pub other_edge: Hsla,
}

pub struct Preedit {
    pub text: ShapedLine,
    /// Where it starts.
    pub column: u16,
    pub row: u16,
}

#[derive(Clone, Copy)]
pub struct SceneCursor {
    pub column: u16,
    pub row: u16,
    pub wide: bool,
    pub shape: CursorShape,
    pub color: Hsla,
    /// The text under a block.
    pub text: Hsla,
    /// How far it still is from its cell, across and down, in cells.
    pub away: (f32, f32),
    pub trail: CursorTrail,
    /// The same for the end of the trail.
    pub tail: (f32, f32),
}

impl Scene {
    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        if let Some(background) = self.background {
            window.paint_quad(fill(bounds, background));
        }
        if let Some(around) = self.around {
            window.paint_quad(fill(bounds, around));
        }
        if self.spreads {
            self.paint_edges(bounds, window);
        }
        let clip = ContentMask {
            bounds: self.grid.bounds(),
        };
        window.with_content_mask(Some(clip), |window| {
            self.paint_images(ImageLayer::BelowBackground, window);
            window.paint_layer(|window| self.paint_backgrounds(window));
            self.paint_images(ImageLayer::BelowText, window);
            window.paint_layer(|window| self.paint_matches(false, window));
            window.paint_layer(|window| self.paint_selection(window));
            window.paint_layer(|window| self.paint_matches(true, window));
            window.paint_layer(|window| self.paint_text(window, cx));
            self.paint_images(ImageLayer::AboveText, window);
            if let Some(flash) = self.flash {
                window.paint_layer(|window| self.paint_selected(flash, window));
            }
            if let Some(cursor) = self.cursor {
                self.paint_cursor(cursor, window, cx);
            }
            self.paint_preedit(window, cx);
        });
    }

    fn lines(&self) -> impl Iterator<Item = (i32, &RowDrawing)> {
        let rows = self.rows.iter().enumerate();
        rows.map(|(index, row)| (index as i32, row.as_ref()))
    }

    fn paint_backgrounds(&self, window: &mut Window) {
        for (row, drawing) in self.lines() {
            for (columns, color) in &drawing.backgrounds {
                window.paint_quad(fill(self.grid.cells(columns, row), *color));
            }
        }
    }

    /// The backgrounds at the edges of the grid go on to the edges of the view.
    fn paint_edges(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let grid = self.grid.bounds();
        let last = self.rows.len().saturating_sub(1) as i32;
        for (row, drawing) in self.lines() {
            let backgrounds = drawing.backgrounds.iter();
            // A single cell of a color is a mark, not the end of a surface.
            for (columns, color) in backgrounds.filter(|(columns, _)| columns.len() > 1) {
                let cells = self.grid.cells(columns, row);
                let (mut from, mut to) = (cells.origin, cells.bottom_right());
                from.y = from.y.max(grid.top());
                to.y = to.y.min(grid.bottom());
                let is_left = columns.start == 0;
                let is_right = columns.end >= self.frame.columns;
                if !(is_left || is_right || row == 0 || row == last) {
                    continue;
                }
                if is_left {
                    from.x = bounds.left();
                }
                if is_right {
                    to.x = bounds.right();
                }
                if row == 0 {
                    from.y = bounds.top();
                }
                if row == last {
                    to.y = bounds.bottom();
                }
                window.paint_quad(fill(Bounds::from_corners(from, to), *color));
            }
        }
    }

    /// The current match is over the selection: the one it comes from would hide it.
    fn paint_matches(&self, current: bool, window: &mut Window) {
        let metrics = &self.grid.metrics;
        let radius = metrics.px((MATCH_RADIUS * metrics.scale).round());
        for (row, line) in self.frame.lines.iter().enumerate() {
            for found in line.matches.iter().filter(|found| found.current == current) {
                let cells = self.grid.cells(&found.columns, row as i32);
                let mut mark = fill(cells, self.matches.other).corner_radii(radius);
                if current {
                    mark.background = self.matches.current.into();
                } else {
                    mark.border_color = self.matches.other_edge;
                    mark.border_widths = gpui::Edges::all(metrics.px(metrics.line));
                }
                window.paint_quad(mark);
            }
        }
    }

    fn paint_selection(&self, window: &mut Window) {
        let Some(color) = self.selection.fill.color() else {
            return self.paint_selected_cells(window);
        };
        self.paint_selected(color, window);
    }

    fn paint_selected(&self, color: Hsla, window: &mut Window) {
        let radius = self.selection.radius.unwrap_or_default();
        for (row, line) in self.frame.lines.iter().enumerate() {
            if let Some(columns) = &line.selected {
                let cells = fill(self.grid.cells(columns, row as i32), color);
                let corners = selection::corners(&self.frame.lines, row, radius);
                window.paint_quad(cells.corner_radii(corners));
            }
        }
    }

    /// Behind each piece of text, a color of its own.
    fn paint_selected_cells(&self, window: &mut Window) {
        for (row, line) in self.frame.lines.iter().enumerate() {
            let Some(selected) = &line.selected else {
                continue;
            };
            for (columns, style) in selection::styles(line, selected) {
                let color = self.selection.fill.of(style);
                window.paint_quad(fill(self.grid.cells(&columns, row as i32), color));
            }
        }
    }

    fn paint_text(&self, window: &mut Window, cx: &mut App) {
        for (row, drawing) in self.lines() {
            let line = &self.frame.lines[row as usize];
            let color = |column: u16, color: Hsla| {
                let mut matches = line.matches.iter();
                let found = matches.find(|found| found.columns.contains(&column));
                let selected = line.selected.as_ref();
                if found.is_some_and(|found| found.current) {
                    self.matches.on_current
                } else if selected.is_some_and(|selected| selected.contains(&column)) {
                    self.selection.text_at(line, column)
                } else if found.is_some() {
                    self.foreground
                } else {
                    color
                }
            };
            for sprite in &drawing.sprites {
                if self.blink_on || !sprite.blink {
                    self.paint_sprite(row, sprite, color(sprite.column, sprite.color), window, cx);
                }
            }
            for glyph in &drawing.glyphs {
                if self.blink_on || !glyph.blink {
                    self.paint_glyph(row, glyph, color(glyph.column, glyph.color), window);
                }
            }
            for line in &drawing.lines {
                self.paint_line(row, line, window, cx);
            }
        }
        for (row, columns) in &self.link {
            let line = TextLine {
                columns: columns.clone(),
                kind: TextLineKind::Under(Underline::Single),
                color: self.foreground,
            };
            self.paint_line(*row, &line, window, cx);
        }
    }

    fn paint_glyph(&self, row: i32, placed: &PlacedGlyph, color: Hsla, window: &mut Window) {
        let metrics = &self.grid.metrics;
        let glyph = &placed.glyph;
        let place = point(metrics.px(glyph.x), metrics.px(metrics.baseline + glyph.y));
        let origin = self.grid.cell(placed.column, row) + place;
        let result = if glyph.emoji {
            window.with_element_opacity(self.opacity, |window| {
                window.paint_emoji_with_color(origin, glyph.font, glyph.id, glyph.size, color)
            })
        } else {
            window.paint_glyph(origin, glyph.font, glyph.id, glyph.size, color)
        };
        if let Err(error) = result {
            log::debug!("a glyph was not painted: {error}");
        }
    }

    fn paint_sprite(
        &self,
        row: i32,
        placed: &PlacedSprite,
        color: Hsla,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint_shape(row, placed.column, &placed.shape, color, window, cx);
    }

    fn paint_shape(
        &self,
        row: i32,
        column: u16,
        shape: &Shape,
        color: Hsla,
        window: &mut Window,
        cx: &mut App,
    ) {
        let bounds = self.grid.cells(&(column..column + 1), row);
        let place = TransformationMatrix::unit();
        let result = window.paint_svg(
            bounds,
            shape.name.clone(),
            Some(shape.svg.as_bytes()),
            place,
            color,
            cx,
        );
        if let Err(error) = result {
            log::debug!("a shape was not painted: {error}");
        }
    }

    fn paint_line(&self, row: i32, line: &TextLine, window: &mut Window, cx: &mut App) {
        let metrics = &self.grid.metrics;
        let mut rule = |top: f32| {
            let cells = self.grid.cells(&line.columns, row);
            let bounds = Bounds {
                origin: cells.origin + point(px(0.0), metrics.px(top)),
                size: size(cells.size.width, metrics.px(metrics.line)),
            };
            window.paint_quad(fill(bounds, line.color));
        };
        match line.kind {
            TextLineKind::Over => rule(0.0),
            TextLineKind::Through => rule(metrics.strike),
            TextLineKind::Under(Underline::Double) => {
                let top = metrics.underline.min(metrics.height - metrics.line * 3.0);
                rule(top);
                rule(top + metrics.line * 2.0);
            }
            TextLineKind::Under(kind) => {
                let cell = metrics.sprite();
                let Some(shape) = Shape::underline(kind, cell, metrics.underline as u32) else {
                    return rule(metrics.underline);
                };
                for column in line.columns.clone() {
                    self.paint_shape(row, column, &shape, line.color, window, cx);
                }
            }
        }
    }

    fn paint_images(&self, layer: ImageLayer, window: &mut Window) {
        for (image, pixels) in self.frame.images.iter().zip(&self.images) {
            if let Some(pixels) = pixels
                && image.layer == layer
            {
                self.paint_image(image, pixels.clone(), window);
            }
        }
    }

    fn paint_image(&self, image: &Image, pixels: Arc<RenderImage>, window: &mut Window) {
        let (at, source) = (&image.bounds, &image.source);
        if source.width == 0 || source.height == 0 {
            return;
        }
        let shown = Bounds {
            origin: self.grid.place(at.x, at.y),
            size: self.grid.size(at.width, at.height),
        };
        // The whole image, so large that its part falls on the cells.
        let across = shown.size.width / source.width as f32;
        let down = shown.size.height / source.height as f32;
        let border = BORDER as f32;
        let (left, top) = (source.x as f32 + border, source.y as f32 + border);
        let width = image.pixels.width as f32 + border * 2.0;
        let height = image.pixels.height as f32 + border * 2.0;
        let whole = Bounds {
            origin: shown.origin - point(across * left, down * top),
            size: size(across * width, down * height),
        };
        let result = window.with_element_opacity(self.opacity, |window| {
            window.paint_image(shown, whole, Default::default(), pixels, 0, false)
        });
        if let Err(error) = result {
            log::debug!("an image was not painted: {error}");
        }
    }

    fn paint_cursor(&self, cursor: SceneCursor, window: &mut Window, cx: &mut App) {
        let metrics = &self.grid.metrics;
        let width = if cursor.wide { 2 } else { 1 };
        let (across, down) = cursor.away;
        let (left, top) = (
            f32::from(cursor.column) + across,
            f32::from(cursor.row) + down,
        );
        let cell = Bounds {
            origin: self.grid.place(left, top),
            size: self.grid.size(width as f32, 1.0),
        };
        self.paint_trail(cursor, cell, window);
        let round = |shape: Bounds<Pixels>| {
            let most = shape.size.width.min(shape.size.height) / 2.0;
            self.cursor_radius.unwrap_or_default().min(most)
        };
        match cursor.shape {
            CursorShape::Bar => {
                let thickness = self.cursor_thickness();
                let bar = Bounds {
                    origin: cell.origin,
                    size: size(metrics.px(thickness), cell.size.height),
                };
                window.paint_quad(fill(bar, cursor.color).corner_radii(round(bar)));
            }
            CursorShape::Underline => {
                let thickness = self.cursor_thickness();
                let top = metrics.height - thickness;
                let line = Bounds {
                    origin: cell.origin + point(px(0.0), metrics.px(top)),
                    size: size(cell.size.width, metrics.px(thickness)),
                };
                window.paint_quad(fill(line, cursor.color).corner_radii(round(line)));
            }
            CursorShape::BlockHollow => {
                let mut border = outline(cell, cursor.color, Default::default());
                border.border_widths = gpui::Edges::all(metrics.px(self.cursor_thickness()));
                window.paint_quad(border.corner_radii(round(cell)));
            }
            _ => {
                window.paint_quad(fill(cell, cursor.color).corner_radii(round(cell)));
                let clip = ContentMask { bounds: cell };
                window.with_content_mask(Some(clip), |window| {
                    window.paint_layer(|window| {
                        // Between two cells, it is over the text of both.
                        let columns = left.floor() as u16..(left + width as f32).ceil() as u16;
                        for row in top.floor() as u16..(top + 1.0).ceil() as u16 {
                            self.paint_text_under(row, &columns, cursor.text, window, cx);
                        }
                    });
                });
            }
        }
    }

    fn paint_trail(&self, cursor: SceneCursor, cell: Bounds<Pixels>, window: &mut Window) {
        let (across, down) = cursor.tail;
        let column = f32::from(cursor.column) + across;
        let row = f32::from(cursor.row) + down;
        let shape = |cell: Bounds<Pixels>| match cursor.shape {
            CursorShape::Bar => {
                let thickness = self.grid.metrics.px(self.cursor_thickness());
                Bounds::new(cell.origin, size(thickness, cell.size.height))
            }
            _ => cell,
        };
        let from = Bounds::new(self.grid.place(column, row), cell.size);
        let cells = across.hypot(down);
        cursor_trail::paint(
            cursor.trail,
            shape(from),
            shape(cell),
            cells,
            cursor.color,
            window,
        );
    }

    /// In device pixels, and always at least one.
    fn cursor_thickness(&self) -> f32 {
        let thickness = self.cursor_line.as_f32() * self.grid.metrics.scale;
        thickness.round().max(1.0)
    }

    /// Paints the text of a block cursor again, over the block. A ligature is painted whole: only
    /// its part in the cell is seen.
    fn paint_text_under(
        &self,
        row: u16,
        columns: &Range<u16>,
        color: Hsla,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(drawing) = self.rows.get(usize::from(row)) else {
            return;
        };
        let row = i32::from(row);
        for sprite in &drawing.sprites {
            if columns.contains(&sprite.column) {
                self.paint_sprite(row, sprite, color, window, cx);
            }
        }
        for glyph in &drawing.glyphs {
            if glyph.word.start < columns.end && columns.start < glyph.word.end {
                self.paint_glyph(row, glyph, color, window);
            }
        }
    }

    fn paint_preedit(&self, window: &mut Window, cx: &mut App) {
        let Some(preedit) = &self.preedit else {
            return;
        };
        let height = self.grid.row_height();
        let bounds = Bounds {
            origin: self.grid.cell(preedit.column, preedit.row.into()),
            size: size(preedit.text.width(), height),
        };
        let background = row::color(self.frame.colors.background);
        window.paint_layer(|window| window.paint_quad(fill(bounds, background)));
        let result = preedit
            .text
            .paint(bounds.origin, height, TextAlign::Left, None, window, cx);
        if let Err(error) = result {
            log::debug!("the text of the input method was not painted: {error}");
        }
    }
}
