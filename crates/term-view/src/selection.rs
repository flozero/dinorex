//! The colors and the corners of the selection.

use std::ops::Range;

use dinorex_term::{Frame, Line, Rgb, Style};
use dinorex_ui::{SelectionColor, Settings, TerminalColors};
use gpui::{Corners, Hsla, Pixels, px, rgb};

use crate::row::color;

const RADIUS: Pixels = px(4.0);

#[derive(Clone, Debug)]
pub struct Selection {
    pub fill: Paint,
    pub text: Paint,
    /// For round corners.
    pub radius: Option<Pixels>,
}

/// A color, or one that depends on the text.
#[derive(Clone, Debug)]
pub struct Paint {
    from: SelectionColor,
    theme: Hsla,
    /// The ones of text without its own.
    foreground: Hsla,
    background: Hsla,
}

impl Selection {
    pub fn new(settings: &Settings, colors: &TerminalColors, frame: &Frame) -> Self {
        let paint = |from, theme: u32| Paint {
            from,
            theme: rgb(theme).into(),
            foreground: color(frame.colors.foreground),
            background: color(frame.colors.background),
        };
        Selection {
            fill: paint(settings.selection_background, colors.selection),
            text: paint(settings.selection_foreground, colors.selection_text),
            radius: settings.selection_rounded.then_some(RADIUS),
        }
    }

    /// Changes each color, for a pane without the focus.
    pub fn map(self, change: impl Fn(Hsla) -> Hsla) -> Self {
        let paint = |paint: Paint| Paint {
            theme: change(paint.theme),
            foreground: change(paint.foreground),
            background: change(paint.background),
            ..paint
        };
        Selection {
            fill: paint(self.fill),
            text: paint(self.text),
            ..self
        }
    }

    pub fn text_at(&self, line: &Line, column: u16) -> Hsla {
        let run = || {
            let mut runs = line.row.runs.iter();
            runs.find(|run| run.columns.contains(&column))
        };
        match self.text.color() {
            Some(color) => color,
            None => self.text.of(run().map(|run| &run.style)),
        }
    }
}

impl Paint {
    /// The same for every cell, or `None`.
    pub fn color(&self) -> Option<Hsla> {
        (self.from == SelectionColor::Theme).then_some(self.theme)
    }

    /// `None`: cells without text or color.
    pub fn of(&self, style: Option<&Style>) -> Hsla {
        let own = |value: Option<Rgb>, usual: Hsla| value.map_or(usual, color);
        match self.from {
            SelectionColor::Theme => self.theme,
            SelectionColor::CellForeground => {
                own(style.map(|style| style.foreground), self.foreground)
            }
            SelectionColor::CellBackground => {
                own(style.and_then(|style| style.background), self.background)
            }
        }
    }
}

/// The selected columns, cut where the style changes. `None` after the end of the text.
pub fn styles<'a>(line: &'a Line, selected: &Range<u16>) -> Vec<(Range<u16>, Option<&'a Style>)> {
    let mut all = Vec::new();
    let mut end = selected.start;
    for run in &line.row.runs {
        let columns = run.columns.start.max(selected.start)..run.columns.end.min(selected.end);
        if !columns.is_empty() {
            end = columns.end;
            all.push((columns, Some(&run.style)));
        }
    }
    if end < selected.end {
        all.push((end..selected.end, None));
    }
    all
}

/// A corner is round where the lines above and below do not go on.
pub fn corners(lines: &[Line], row: usize, radius: Pixels) -> Corners<Pixels> {
    let selected = |row: Option<usize>| lines.get(row?)?.selected.clone();
    let Some(own) = selected(Some(row)) else {
        return Corners::default();
    };
    let (above, below) = (selected(row.checked_sub(1)), selected(Some(row + 1)));
    let corner = |beside: &Option<Range<u16>>, column: u16| match beside {
        Some(beside) if beside.contains(&column) => px(0.0),
        _ => radius,
    };
    let last = own.end.saturating_sub(1);
    Corners {
        top_left: corner(&above, own.start),
        top_right: corner(&above, last),
        bottom_left: corner(&below, own.start),
        bottom_right: corner(&below, last),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn lines(selected: &[Option<Range<u16>>]) -> Vec<Line> {
        let line = |selected: &Option<Range<u16>>| Line {
            id: Default::default(),
            row: Arc::new(dinorex_term::Row {
                key: 0,
                text: String::new(),
                cells: Vec::new(),
                runs: Vec::new(),
            }),
            selected: selected.clone(),
            matches: Vec::new(),
        };
        selected.iter().map(line).collect()
    }

    #[test]
    fn a_corner_is_square_where_the_selection_goes_on() {
        let lines = lines(&[Some(5..10), Some(0..10), Some(0..3), None]);
        let round = px(4.0);
        let first = corners(&lines, 0, round);
        assert_eq!((first.top_left, first.top_right), (round, round));
        assert_eq!((first.bottom_left, first.bottom_right), (px(0.0), px(0.0)));
        let second = corners(&lines, 1, round);
        assert_eq!((second.top_left, second.top_right), (round, px(0.0)));
        assert_eq!((second.bottom_left, second.bottom_right), (px(0.0), round));
        assert_eq!(corners(&lines, 2, round).bottom_right, round);
        assert_eq!(corners(&lines, 3, round), Corners::default());
    }
}
