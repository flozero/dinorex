mod copy;
mod engine;
mod images;
mod links;
mod packing;
mod prompts;
mod rows;
mod search;
mod selection;
mod view;

use rex_client::StreamSize;

use crate::{Frame, Screen};

/// A screen of 20 columns and 5 rows, with cells of 10 by 20 pixels.
fn screen(output: &str) -> Screen {
    let mut screen = Screen::new(20, 5).unwrap();
    screen.resize(&size(20, 5)).unwrap();
    screen.write(output.as_bytes());
    screen
}

fn size(cols: u16, rows: u16) -> StreamSize {
    StreamSize {
        cols,
        rows,
        cell_width_px: 10,
        cell_height_px: 20,
        owner: None,
    }
}

/// The numbers from `first` to `last`, each on its line.
fn count(first: u32, last: u32) -> String {
    let mut lines = Vec::new();
    for number in first..=last {
        lines.push(number.to_string());
    }
    lines.join("\r\n")
}

fn texts(frame: &Frame) -> Vec<&str> {
    let mut texts = Vec::new();
    for line in &frame.lines {
        texts.push(line.row.text.as_str());
    }
    texts
}
