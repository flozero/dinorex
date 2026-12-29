//! Paints a terminal screen: background quads, then one shaped line per row.

use dinorex_term::{Cell, Screen};
use gpui::{
    Bounds, Font, FontFallbacks, FontStyle, FontWeight, Hsla, IntoElement, Pixels, SharedString,
    StrikethroughStyle, Styled, TextAlign, TextRun, UnderlineStyle, Window, canvas, fill, font,
    point, px, rgb, size,
};

const FONT_SIZE: Pixels = px(14.);
const LINE_HEIGHT: Pixels = px(20.);

type Rgb = (u8, u8, u8);

fn color((r, g, b): Rgb) -> Hsla {
    rgb(u32::from_be_bytes([0, r, g, b])).into()
}

fn terminal_font() -> Font {
    let mut font = font("JetBrainsMono Nerd Font");
    font.fallbacks = Some(FontFallbacks::from_fonts(vec!["Noto Color Emoji".into()]));
    font
}

fn text_run(cell: &Cell) -> TextRun {
    let mut font = terminal_font();
    if cell.bold {
        font.weight = FontWeight::BOLD;
    }
    if cell.italic {
        font.style = FontStyle::Italic;
    }
    TextRun {
        len: cell.text.len(),
        font,
        color: color((cell.fg.r, cell.fg.g, cell.fg.b)),
        background_color: None,
        underline: cell.underline.then(|| UnderlineStyle {
            thickness: px(1.),
            color: None,
            wavy: false,
        }),
        strikethrough: cell.strikethrough.then(|| StrikethroughStyle {
            thickness: px(1.),
            color: None,
        }),
    }
}

fn paint_row(
    row: &[Cell],
    origin: gpui::Point<Pixels>,
    cell_width: Pixels,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let mut text = String::new();
    let mut runs: Vec<TextRun> = Vec::new();
    let mut positions = Vec::new();
    for cell in row {
        let x = cell_width * cell.col as f32;
        if let Some(bg) = cell.bg {
            let area = size(cell_width * cell.width as f32, LINE_HEIGHT);
            let at = origin + point(x, px(0.));
            window.paint_quad(fill(Bounds::new(at, area), color((bg.r, bg.g, bg.b))));
        }
        positions.push((text.len(), x));
        text.push_str(&cell.text);
        let run = text_run(cell);
        match runs.last_mut() {
            Some(last)
                if (TextRun {
                    len: run.len,
                    ..last.clone()
                }) == run =>
            {
                last.len += run.len
            }
            _ => runs.push(run),
        }
    }
    let width = cell_width * row.len() as f32;
    let line = window
        .text_system()
        .shape_line(SharedString::from(text), FONT_SIZE, &runs, None)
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
            screen.terminal.vt_write(vt.as_bytes());
            screen.refresh().expect("render state");

            let font_id = window.text_system().resolve_font(&terminal_font());
            let cell_width = window
                .text_system()
                .ch_advance(font_id, FONT_SIZE)
                .expect("font has a 0");
            for (y, row) in screen.rows.iter().enumerate() {
                let origin = bounds.origin + point(px(0.), LINE_HEIGHT * y as f32);
                paint_row(row, origin, cell_width, window, cx);
            }
            if let Some(cursor) = screen.cursor {
                let at = point(cell_width * cursor.x as f32, LINE_HEIGHT * cursor.y as f32);
                window.paint_quad(fill(
                    Bounds::new(bounds.origin + at, size(cell_width, LINE_HEIGHT)),
                    gpui::rgba(0xd7d9e0b0),
                ));
            }
        },
    )
    .size_full()
}
