//! Terminal state without any UI: libghostty-vt in, rows of styled cells out.

use ghostty_vt::render::{CellIterator, CursorVisualStyle, Dirty, RowIterator};
use ghostty_vt::screen::CellWide;
use ghostty_vt::style::{RgbColor, Underline};
use ghostty_vt::{RenderState, Terminal, TerminalOptions};

pub type Result<T> = std::result::Result<T, ghostty_vt::Error>;

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub text: String,
    /// 2 for a wide character, 1 otherwise. Wide tails are left out of the row.
    pub width: u16,
    pub col: u16,
    pub fg: RgbColor,
    pub bg: Option<RgbColor>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Cursor {
    pub x: u16,
    pub y: u16,
    pub shape: CursorVisualStyle,
}

pub struct Screen {
    pub terminal: Terminal,
    render: RenderState,
    row_iter: RowIterator,
    cell_iter: CellIterator,
    pub rows: Vec<Vec<Cell>>,
    pub cursor: Option<Cursor>,
    pub foreground: RgbColor,
    pub background: RgbColor,
}

impl Screen {
    pub fn new(cols: u16, rows: u16) -> Result<Self> {
        Self::from_terminal(Terminal::new(TerminalOptions {
            cols,
            rows,
            ..Default::default()
        })?)
    }

    pub fn from_terminal(terminal: Terminal) -> Result<Self> {
        let mut screen = Self {
            terminal,
            render: RenderState::new()?,
            row_iter: RowIterator::new()?,
            cell_iter: CellIterator::new()?,
            rows: Vec::new(),
            cursor: None,
            foreground: RgbColor { r: 0, g: 0, b: 0 },
            background: RgbColor { r: 0, g: 0, b: 0 },
        };
        screen.refresh()?;
        Ok(screen)
    }

    /// Reads the changed rows only and returns their indexes.
    pub fn refresh(&mut self) -> Result<Vec<u16>> {
        let snapshot = self.render.update(&self.terminal)?;
        let colors = snapshot.colors()?;
        self.foreground = colors.foreground;
        self.background = colors.background;
        let cursor = snapshot.cursor()?;
        self.cursor = cursor.viewport.filter(|_| cursor.visible).map(|at| Cursor {
            x: at.x,
            y: at.y,
            shape: cursor.visual_style,
        });
        self.rows.resize(snapshot.rows()? as usize, Vec::new());

        let all = snapshot.dirty()? == Dirty::Full;
        let mut changed = Vec::new();
        let mut rows = self.row_iter.update(&snapshot)?;
        let mut y = 0;
        while let Some(row) = rows.next() {
            if all || row.dirty()? {
                let line = &mut self.rows[y as usize];
                line.clear();
                let mut cells = self.cell_iter.update(row)?;
                let mut col = 0;
                while let Some(cell) = cells.next() {
                    let wide = cell.raw_cell()?.wide()?;
                    if !matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead) {
                        let style = cell.style()?;
                        let mut fg = cell.fg_color()?.unwrap_or(colors.foreground);
                        let mut bg = cell.bg_color()?;
                        if style.inverse {
                            (fg, bg) = (bg.unwrap_or(colors.background), Some(fg));
                        }
                        let mut text: String = cell.graphemes()?.into_iter().collect();
                        if text.is_empty() || style.invisible {
                            text = " ".into();
                        }
                        line.push(Cell {
                            text,
                            width: if wide == CellWide::Wide { 2 } else { 1 },
                            col,
                            fg,
                            bg,
                            bold: style.bold,
                            italic: style.italic,
                            underline: style.underline != Underline::None,
                            strikethrough: style.strikethrough,
                        });
                    }
                    col += 1;
                }
                changed.push(y);
            }
            y += 1;
        }
        snapshot.clean()?;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ghostty_vt::render::ImageIterator;
    use ghostty_vt::search::Search;
    use ghostty_vt::selection::{FormatOptions, SelectWordOptions};
    use ghostty_vt::snapshot;
    use ghostty_vt::terminal::{Point, PointCoordinate};

    #[test]
    fn only_dirty_rows_are_read() {
        let mut screen = Screen::new(20, 5).unwrap();
        screen.terminal.vt_write(b"one\r\ntwo\r\nthree");
        screen.refresh().unwrap();
        assert!(screen.refresh().unwrap().is_empty());
        screen.terminal.vt_write(b"\x1b[2;1HTWO");
        let changed = screen.refresh().unwrap();
        println!("changed rows: {changed:?}");
        assert!(changed.contains(&1) && changed.len() < 5);
    }

    #[test]
    fn snapshot_round_trip() {
        let mut screen = Screen::new(20, 3).unwrap();
        screen
            .terminal
            .vt_write(b"\x1b[31mred\x1b[0m\r\n1\r\n2\r\n3\r\n4");
        let bytes = snapshot::encode(&screen.terminal).unwrap();
        assert_eq!(&bytes[..8], b"GHOSTSNP");
        println!(
            "envelope version: {}",
            u16::from_le_bytes([bytes[8], bytes[9]])
        );
        let copy = snapshot::Decoder::from_slice(&bytes).decode().unwrap();
        assert_eq!(copy.scrollback_rows().unwrap(), 2);
        screen.refresh().unwrap();
        assert_eq!(Screen::from_terminal(copy).unwrap().rows, screen.rows);
    }

    /// Set GHOSTSNP_FILE to a snapshot captured from a real Rex server.
    #[test]
    fn decodes_a_rex_snapshot() {
        let Ok(path) = std::env::var("GHOSTSNP_FILE") else {
            return;
        };
        let bytes = std::fs::read(path).unwrap();
        let screen =
            Screen::from_terminal(snapshot::Decoder::from_slice(&bytes).decode().unwrap()).unwrap();
        for row in &screen.rows {
            println!(
                "{}",
                row.iter()
                    .map(|cell| cell.text.as_str())
                    .collect::<String>()
            );
        }
    }

    #[test]
    fn search_selection_and_links() {
        let mut terminal = Terminal::new(TerminalOptions {
            cols: 40,
            rows: 3,
            ..Default::default()
        })
        .unwrap();
        terminal.vt_write(
            b"foo bar\r\n\x1b]8;;https://example.com\x1b\\link\x1b]8;;\x1b\\ foo\r\nx\r\ny",
        );

        let mut search = Search::new(&terminal).unwrap();
        search.set_needle(&terminal, Some("foo")).unwrap();
        search.run(&terminal).unwrap();
        assert_eq!(search.total_matches().unwrap(), 2);

        let at = |x, y| {
            terminal
                .grid_ref(Point::Screen(PointCoordinate { x, y }))
                .unwrap()
        };
        let word = terminal
            .select_word(SelectWordOptions::new(at(5, 0)))
            .unwrap()
            .unwrap();
        let text = terminal
            .format_selection_alloc(FormatOptions::new().with_selection(&word))
            .unwrap()
            .unwrap();
        assert_eq!(&text[..], b"bar");

        let mut uri = [0; 64];
        let len = at(1, 1).hyperlink_uri(&mut uri).unwrap();
        assert_eq!(&uri[..len], b"https://example.com");
    }

    #[test]
    fn kitty_image_placement() {
        let mut terminal = Terminal::new(TerminalOptions {
            cols: 20,
            rows: 5,
            ..Default::default()
        })
        .unwrap();
        terminal.resize(20, 5, 10, 20).unwrap();
        // One 1x1 RGBA pixel, transmitted and displayed over 4x2 cells.
        terminal.vt_write(b"\x1b_Ga=T,f=32,s=1,v=1,i=7,c=4,r=2;/wAA/w==\x1b\\");
        let mut render = RenderState::new().unwrap();
        let snapshot = render.update(&terminal).unwrap();
        let mut images = ImageIterator::new().unwrap();
        let mut images = images.update(&snapshot).unwrap();
        let image = images.next().unwrap().unwrap();
        println!("{image:?}");
        assert_eq!(
            (image.image_id, image.grid_cols, image.grid_rows),
            (7, 4, 2)
        );
        let pixels = terminal.kitty_graphics().unwrap().image(7).unwrap();
        assert_eq!(pixels.data().unwrap(), [255, 0, 0, 255]);
    }
}
