//! From the last frame of the terminal to what the window paints.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dinorex_term::{Cursor, CursorShape, Frame};
use dinorex_ui::settings::ShownWhen;
use dinorex_ui::{AnimationStyle, CursorTrail, Settings, TerminalColors, Theme};
use gpui::{
    App, Bounds, Context, CursorStyle, ElementInputHandler, Entity, Hitbox, HitboxBehavior, Hsla,
    Pixels, TextRun, UnderlineStyle, Window, fill, px, rgb,
};

use crate::cursor_glide::CursorGlide;
use crate::find_bar::FOUND_DIM;
use crate::fonts::Fonts;
use crate::grid::{Grid, Padding};
use crate::mouse;
use crate::paint::{MatchColors, Preedit, Scene, SceneCursor};
use crate::program_color::Edges;
use crate::row::{self, Dim};
use crate::scroll;
use crate::selection::Selection;
use crate::shape::Shaper;
use crate::view::{TerminalView, cursor_shape};

/// How long the selection stays bright after a copy, and how long it takes to fade.
pub const FLASH: Duration = Duration::from_millis(180);
const FLASH_FADE: Duration = Duration::from_millis(800);
/// Text that blinks, when the cursor does not.
const TEXT_BLINK: Duration = Duration::from_millis(600);
/// The corners of a round cursor, in points.
const CURSOR_RADIUS: Pixels = px(2.0);

pub struct Prepared {
    scene: Scene,
    hitbox: Hitbox,
    pointer: CursorStyle,
    scrollbar: Option<(Bounds<Pixels>, Hsla)>,
}

impl TerminalView {
    /// Runs once for each drawing, when the place of the view is known.
    pub(crate) fn prepare(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Prepared {
        let now = Instant::now();
        let frame = self.frame.clone();
        if let Some(at) = self.links.frame_changed(&frame) {
            self.look_for_link(at, cx);
        }
        self.update_shaper(window, cx);
        self.update_grid(bounds, window, cx);
        if self.scrollbar.window_changed(window.viewport_size()) {
            self.show_scrollbar(cx);
        }
        self.mouse.pane = bounds;

        let scene = self.scene(frame, now, window, cx);
        self.update_blink(window, cx);
        let moves = self.scrollbar.is_fading(now)
            || self.cursor_glide.is_moving(now)
            || self.cursor_trail.is_moving(now);
        if moves || scene.flash.is_some() {
            window.request_animation_frame();
        }
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        self.mouse.hitbox = Some(hitbox.clone());
        Prepared {
            scrollbar: self.scrollbar(bounds, now, cx),
            pointer: self.pointer(),
            hitbox,
            scene,
        }
    }

    fn update_shaper(&mut self, window: &Window, cx: &App) {
        let (size, scale) = (self.font_size(cx), window.scale_factor());
        let fits = |shaper: &Shaper| shaper.fits(size, scale);
        if !self.shaper.as_ref().is_some_and(fits) {
            let text = window.text_system();
            let fonts = Fonts::new(Settings::get(cx), text);
            let shaper = Shaper::new(fonts, size, scale, text);
            self.shaper = Some(shaper);
            self.rows.clear();
        }
    }

    /// Places the cells, and asks for another size when their number changed.
    fn update_grid(&mut self, bounds: Bounds<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let Some(shaper) = &self.shaper else {
            return;
        };
        let padding = self.padding.unwrap_or_else(|| default_padding(cx));
        let grid = Grid::new(bounds, padding, shaper.metrics);
        let before = self.grid.replace(grid);
        if before.is_none() && window.is_window_active() {
            self.claim(cx);
        } else if before.map(|before| before.term_size()) != Some(grid.term_size()) {
            self.send_size(cx);
        }
    }

    fn scene(
        &mut self,
        frame: Arc<Frame>,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Scene {
        let colors = Theme::get(cx).terminal.clone();
        let settings = Settings::get(cx);
        let selection = Selection::new(settings, &colors, &frame);
        let cursor_line = settings.cursor_thickness;
        let cursor_radius = settings.cursor_rounded.then_some(CURSOR_RADIUS);
        let text = window.text_system().clone();
        let dim = self.inactive.then(|| dim(cx));
        let color = |value: Hsla| dim.map_or(value, |dim| dim.apply(value));
        self.rows.set_dim(found_dim(&frame, dim, cx).or(dim));
        self.rows.set_background(frame.colors.background);
        let mut rows = Vec::with_capacity(frame.lines.len());
        if let Some(shaper) = &mut self.shaper {
            for line in &frame.lines {
                rows.push(self.rows.get(&line.row, shaper, &text));
            }
        }
        self.rows.keep(&frame);
        let grid = self.grid.unwrap_or_default().scrolled(frame.scroll);
        let background = row::color(frame.colors.background);
        let edges = Edges::of(&frame, settings.padding_color);
        let changed = !frame.lines.is_empty() && background != hue(colors.background);
        Scene {
            rows,
            grid,
            images: self.images.textures(&frame, window, cx),
            background: changed.then_some(color(background)),
            around: edges.color.map(|around| color(row::color(around))),
            spreads: edges.spread,
            selection: selection.map(color),
            cursor_line,
            cursor_radius,
            flash: self.flash(now, cx),
            matches: match_colors(cx, color),
            cursor: self
                .cursor(&frame, &colors, window, cx)
                .map(|cursor| SceneCursor {
                    color: color(cursor.color),
                    ..cursor
                }),
            blink_on: self.blink.is_on(),
            link: self.links.underlined(),
            preedit: self.preedit(&frame, window, cx),
            foreground: color(row::color(frame.colors.foreground)),
            opacity: dim.map(|dim| dim.opacity),
            frame,
        }
    }

    /// Where a cursor that slides is, and the end of its trail.
    fn cursor_away(&mut self, frame: &Frame, focused: bool, cx: &App) -> [(f32, f32); 2] {
        let settings = Settings::get(cx);
        let animates = settings.animation != AnimationStyle::Off && !cx.reduce_motion();
        let cursor = frame.cursor.filter(|_| animates && focused);
        let (top, now) = (frame.scroll.top, Instant::now());
        let step = |glide: &mut CursorGlide, wanted: bool| {
            let Some(cursor) = cursor.filter(|_| wanted) else {
                glide.stop();
                return (0.0, 0.0);
            };
            glide.step(cursor.column, cursor.row, top, now)
        };
        let has_trail = settings.cursor_trail != CursorTrail::Off;
        [
            step(&mut self.cursor_glide, settings.cursor_smooth),
            step(&mut self.cursor_trail, has_trail),
        ]
    }

    fn cursor(
        &mut self,
        frame: &Frame,
        colors: &TerminalColors,
        window: &Window,
        cx: &App,
    ) -> Option<SceneCursor> {
        let cursor = frame.cursor?;
        let focused = self.has_keyboard(window);
        let settings = Settings::get(cx);
        let blinks = cursor.blinking && settings.blink_interval().is_some();
        if focused && blinks && !self.blink.is_on() {
            return None;
        }
        let palette = &Theme::get(cx).palette;
        let own = frame.colors.cursor.map(row::color);
        let own = own.unwrap_or(hue(colors.cursor));
        let (color, text) = if frame.copying.is_some() {
            (palette.accent_solid, palette.accent_on_solid)
        } else if own == hue(colors.cursor) {
            (own, hue(colors.cursor_text))
        } else {
            (own, row::color(frame.colors.background))
        };
        let [away, tail] = self.cursor_away(frame, focused, cx);
        Some(SceneCursor {
            column: cursor.column,
            row: cursor.row,
            wide: cursor.wide,
            shape: if !focused {
                CursorShape::BlockHollow
            } else if settings.force_cursor_style {
                cursor_shape(settings.cursor_style)
            } else {
                cursor.shape
            },
            color,
            text,
            away,
            trail: settings.cursor_trail,
            tail,
        })
    }

    fn preedit(&self, frame: &Frame, window: &Window, cx: &App) -> Option<Preedit> {
        if self.preedit.is_empty() {
            return None;
        }
        let Cursor { column, row, .. } = frame.cursor?;
        let foreground = row::color(frame.colors.foreground);
        let run = TextRun {
            len: self.preedit.len(),
            font: Fonts::new(Settings::get(cx), cx.text_system())
                .of(false, false)
                .clone(),
            color: foreground,
            underline: Some(UnderlineStyle {
                thickness: px(1.0),
                color: Some(foreground),
                wavy: false,
            }),
            ..Default::default()
        };
        let size = self.font_size(cx);
        let line = window.text_system();
        let text = line.shape_line(self.preedit.clone().into(), size, &[run], None);
        Some(Preedit { text, column, row })
    }

    fn update_blink(&mut self, window: &Window, cx: &mut Context<Self>) {
        let frame = &self.frame;
        let interval = Settings::get(cx).blink_interval();
        let cursor = frame.cursor.is_some_and(|cursor| cursor.blinking);
        let cursor = interval.filter(|_| cursor && self.has_keyboard(window));
        let text = || {
            let mut runs = frame.lines.iter().flat_map(|line| &line.row.runs);
            runs.any(|run| run.style.blink).then_some(TEXT_BLINK)
        };
        let half = window
            .is_window_active()
            .then(|| cursor.or_else(text))
            .flatten();
        self.blink.set_needed(half, cx);
    }

    pub(crate) fn has_keyboard(&self, window: &Window) -> bool {
        self.focus.is_focused(window) && window.is_window_active()
    }

    fn flash(&mut self, now: Instant, cx: &App) -> Option<Hsla> {
        let since = now - self.copied?;
        let fading = since.saturating_sub(FLASH).as_secs_f32() / FLASH_FADE.as_secs_f32();
        if fading >= 1.0 {
            self.copied = None;
            return None;
        }
        // Fast first, then slower.
        let left = (1.0 - fading).powi(3);
        Some(Theme::get(cx).palette.accent_solid.opacity(0.4 * left))
    }

    fn scrollbar(
        &self,
        pane: Bounds<Pixels>,
        now: Instant,
        cx: &App,
    ) -> Option<(Bounds<Pixels>, Hsla)> {
        let opacity = self.scrollbar.opacity(now);
        if opacity == 0.0 || self.moving {
            return None;
        }
        let thumb = scroll::thumb(pane, self.frame.scroll)?;
        let content = Theme::get(cx).palette.content;
        Some((thumb, content.opacity(0.35 * opacity)))
    }

    fn pointer(&self) -> CursorStyle {
        if self.links.is_shown() {
            CursorStyle::PointingHand
        } else if self.scrollbar.held.is_some() || self.program_has_mouse() {
            CursorStyle::Arrow
        } else {
            CursorStyle::IBeam
        }
    }
}

impl Prepared {
    pub fn paint(
        self,
        bounds: Bounds<Pixels>,
        view: &Entity<TerminalView>,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.set_cursor_style(self.pointer, &self.hitbox);
        self.scene.paint(bounds, window, cx);
        if let Some((thumb, color)) = self.scrollbar {
            let radius = thumb.size.width / 2.0;
            window.paint_layer(|window| {
                window.paint_quad(fill(thumb, color).corner_radii(radius));
            });
        }
        mouse::listen(view, self.hitbox, window);
        let focus = view.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, view.clone()), cx);
    }
}

fn hue(value: u32) -> Hsla {
    rgb(value).into()
}

/// The look of a pane without the focus.
pub fn dim(cx: &App) -> Dim {
    let surfaces = &Theme::get(cx).surfaces;
    Dim {
        // Text is mixed with a solid color, also over a window that is not.
        behind: surfaces.window.alpha(1.0).blend(surfaces.pane_inactive),
        opacity: Settings::get(cx).inactive_content_opacity,
    }
}

/// During a search only what was found keeps its colors.
fn found_dim(frame: &Frame, dim: Option<Dim>, cx: &App) -> Option<Dim> {
    frame.found.as_ref()?;
    let own = Dim {
        behind: hue(Theme::get(cx).terminal.background),
        opacity: 1.0,
    };
    let dim = dim.unwrap_or(own);
    Some(Dim {
        opacity: dim.opacity * FOUND_DIM,
        ..dim
    })
}

fn match_colors(cx: &App, color: impl Fn(Hsla) -> Hsla) -> MatchColors {
    let surfaces = &Theme::get(cx).surfaces;
    MatchColors {
        current: color(surfaces.match_current),
        on_current: color(surfaces.on_match_current),
        other: color(surfaces.match_other),
        other_edge: color(surfaces.match_other_edge),
    }
}

/// The header of a pane already leaves some space above the text, when it is there.
fn default_padding(cx: &App) -> Padding {
    let settings = Settings::get(cx);
    Padding {
        sides: settings.terminal_padding_x,
        top: match settings.pane_headers {
            ShownWhen::Always => px(0.),
            _ => settings.terminal_padding_y,
        },
        bottom: settings.terminal_padding_y,
    }
}

/// The cells of a link, as the scene wants them.
pub type LinkCells = Vec<(i32, Range<u16>)>;
