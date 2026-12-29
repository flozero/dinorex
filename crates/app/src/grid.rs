//! Paints a terminal screen: background quads, then one shaped line per row.

use dinorex_term::{Rgb, Row, Run, Screen, Underline};
use gpui::{
    Bounds, Font, FontFallbacks, FontStyle, FontWeight, Hsla, IntoElement, Pixels, SharedString,
    StrikethroughStyle, Styled, TextAlign, TextRun, UnderlineStyle, Window, canvas, fill, font,
    point, px, rgb, size,
};

const FONT_SIZE: Pixels = px(14.);
const LINE_HEIGHT: Pixels = px(20.);

fn color(color: Rgb) -> Hsla {
    rgb(u32::from_be_bytes([0, color.r, color.g, color.b])).into()
}

fn terminal_font() -> Font {
    let mut font = font("JetBrainsMono Nerd Font");
    font.fallbacks = Some(FontFallbacks::from_fonts(vec!["Noto Color Emoji".into()]));
    font
}

fn text_run(run: &Run) -> TextRun {
    let mut font = terminal_font();
    if run.style.bold {
        font.weight = FontWeight::BOLD;
    }
    if run.style.italic {
        font.style = FontStyle::Italic;
    }
    let is_underlined = run.style.underline != Underline::None;
    TextRun {
        len: run.bytes.len(),
        font,
        color: color(run.style.foreground),
        background_color: None,
        underline: is_underlined.then(|| UnderlineStyle {
            thickness: px(1.),
            color: None,
            wavy: false,
        }),
        strikethrough: run.style.strikethrough.then(|| StrikethroughStyle {
            thickness: px(1.),
            color: None,
        }),
    }
}

fn paint_row(
    row: &Row,
    origin: gpui::Point<Pixels>,
    cell_width: Pixels,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let mut runs: Vec<TextRun> = Vec::new();
    for run in &row.runs {
        if let Some(background) = run.style.background {
            let area = size(cell_width * run.columns.len() as f32, LINE_HEIGHT);
            let at = origin + point(cell_width * run.columns.start as f32, px(0.));
            window.paint_quad(fill(Bounds::new(at, area), color(background)));
        }
        runs.push(text_run(run));
    }
    let mut positions = Vec::new();
    for cell in &row.cells {
        positions.push((cell.byte as usize, cell_width * cell.column as f32));
    }
    let columns = row.runs.last().map_or(0, |run| run.columns.end);
    let width = cell_width * columns as f32;
    let line = window
        .text_system()
        .shape_line(SharedString::from(row.text.clone()), FONT_SIZE, &runs, None)
        .with_cell_positions(&positions, width);
    if let Err(error) = line.paint(origin, LINE_HEIGHT, TextAlign::Left, None, window, cx) {
        eprintln!("row not painted: {error}");
    }
}

pub fn grid(vt: &'static str, cols: u16, rows: u16) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let mut screen = Screen::new(cols, rows).expect("terminal");
            screen.write(vt.as_bytes());
            let frame = screen.frame().expect("render state");

            let font_id = window.text_system().resolve_font(&terminal_font());
            let cell_width = window
                .text_system()
                .ch_advance(font_id, FONT_SIZE)
                .expect("font has a 0");
            for (y, line) in frame.lines.iter().enumerate() {
                let origin = bounds.origin + point(px(0.), LINE_HEIGHT * y as f32);
                paint_row(&line.row, origin, cell_width, window, cx);
            }
            if let Some(cursor) = frame.cursor {
                let at = point(
                    cell_width * cursor.column as f32,
                    LINE_HEIGHT * cursor.row as f32,
                );
                window.paint_quad(fill(
                    Bounds::new(bounds.origin + at, size(cell_width, LINE_HEIGHT)),
                    gpui::rgba(0xd7d9e0b0),
                ));
            }
        },
    )
    .size_full()
}
