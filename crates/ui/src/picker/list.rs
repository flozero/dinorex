//! The rows of a page: where they are, and how the selection moves.

use super::search::Place;
use gpui::{Pixels, SharedString, px};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Heading(SharedString),
    Line,
    Item(Place),
    /// Confirms the typed text.
    Typed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub content: Content,
    pub top: Pixels,
    pub height: Pixels,
}

/// A way to move the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Down,
    Up,
    PageDown,
    PageUp,
    First,
    Last,
}

impl Row {
    fn is_selectable(&self) -> bool {
        matches!(self.content, Content::Item(_) | Content::Typed)
    }

    fn bottom(&self) -> Pixels {
        self.top + self.height
    }
}

#[derive(Debug, Default)]
pub struct List {
    pub rows: Vec<Row>,
    padding: Pixels,
}

impl List {
    /// `padding` is above the first row and under the last one.
    pub fn new(padding: Pixels) -> Self {
        Self {
            rows: Vec::new(),
            padding,
        }
    }

    pub fn push(&mut self, content: Content, height: Pixels) {
        let top = self.rows.last().map_or(self.padding, Row::bottom);
        self.rows.push(Row {
            content,
            top,
            height,
        });
    }

    pub fn height(&self) -> Pixels {
        let rows = self.rows.last();
        rows.map_or(px(0.), |row| row.bottom() + self.padding)
    }

    pub fn first(&self) -> Option<usize> {
        self.rows.iter().position(Row::is_selectable)
    }

    pub fn last(&self) -> Option<usize> {
        self.rows.iter().rposition(Row::is_selectable)
    }

    /// The row that can be selected nearest to `index`, for a selection whose item went away.
    pub fn nearest(&self, index: usize) -> Option<usize> {
        let end = index.min(self.rows.len());
        let after = self.rows[end..].iter().position(Row::is_selectable);
        after.map(|offset| end + offset).or_else(|| self.last())
    }

    /// Where the selection goes. It stops at the ends.
    pub fn moved(&self, from: usize, by: Move, viewport: Pixels) -> Option<usize> {
        let after = |index: usize| self.nearest(index);
        let before = |index: usize| {
            let above = self.rows[..=index].iter().rposition(Row::is_selectable);
            above.or_else(|| self.first())
        };
        let from_top = self.rows.get(from)?.top;
        match by {
            Move::Down => after(from + 1),
            Move::Up => before(from.saturating_sub(1)),
            Move::First => self.first(),
            Move::Last => self.last(),
            Move::PageDown => {
                let next = self
                    .rows
                    .partition_point(|row| row.top <= from_top + viewport);
                // At least one row, even if the list shows less than one.
                before(next - 1)
                    .map(|index| index.max(from))
                    .filter(|index| *index > from)
                    .or_else(|| after(from + 1))
            }
            Move::PageUp => {
                let next = self
                    .rows
                    .partition_point(|row| row.top < from_top - viewport);
                after(next)
                    .filter(|index| *index < from)
                    .or_else(|| before(from.saturating_sub(1)))
            }
        }
    }

    /// The rows to draw.
    pub fn visible(&self, scroll: Pixels, viewport: Pixels) -> Range<usize> {
        let start = self.rows.partition_point(|row| row.bottom() <= scroll);
        let end = self.rows.partition_point(|row| row.top < scroll + viewport);
        start..end.max(start)
    }

    /// The least scroll that shows a row, with the heading just above it.
    pub fn reveal(&self, index: usize, scroll: Pixels, viewport: Pixels) -> Pixels {
        let row = &self.rows[index];
        let heading = index.checked_sub(1).map(|above| &self.rows[above]);
        let top = heading
            .filter(|row| !row.is_selectable())
            .unwrap_or(row)
            .top;
        let highest = row.bottom() + self.padding - viewport;
        self.limit(scroll.min(top - self.padding).max(highest), viewport)
    }

    /// The scroll that puts a row in the middle.
    pub fn center(&self, index: usize, viewport: Pixels) -> Pixels {
        let row = &self.rows[index];
        self.limit(row.top + (row.height - viewport) / 2., viewport)
    }

    /// Keeps the scroll inside the list.
    pub fn limit(&self, scroll: Pixels, viewport: Pixels) -> Pixels {
        scroll.min(self.height() - viewport).max(px(0.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two sections of ten rows: a heading at 0 and at 11.
    fn list() -> List {
        let mut list = List::new(px(5.));
        for section in 0..2 {
            list.push(Content::Heading("Title".into()), px(20.));
            for index in 0..10 {
                list.push(Content::Item((section, index)), px(10.));
            }
        }
        list
    }

    const VIEWPORT: Pixels = px(50.);

    fn moved(from: usize, by: Move) -> usize {
        list().moved(from, by, VIEWPORT).expect("a row")
    }

    #[test]
    fn arrows_skip_headings_and_stop_at_the_ends() {
        assert_eq!(moved(1, Move::Down), 2);
        assert_eq!(moved(10, Move::Down), 12);
        assert_eq!(moved(12, Move::Up), 10);
        assert_eq!(moved(1, Move::Up), 1);
        assert_eq!(moved(21, Move::Down), 21);
    }

    #[test]
    fn pages_move_by_what_is_visible() {
        assert_eq!(moved(1, Move::PageDown), 6);
        assert_eq!(moved(6, Move::PageUp), 1);
        assert_eq!(moved(3, Move::PageUp), 1);
        assert_eq!(moved(20, Move::PageDown), 21);
        // A heading is in the way.
        assert_eq!(moved(5, Move::PageDown), 10);
        assert_eq!(moved(12, Move::PageUp), 8);
        assert_eq!(moved(5, Move::First), 1);
        assert_eq!(moved(5, Move::Last), 21);
        // The list is lower than a row.
        assert_eq!(list().moved(5, Move::PageDown, px(4.)), Some(6));
        assert_eq!(list().moved(5, Move::PageUp, px(4.)), Some(4));
    }

    #[test]
    fn only_visible_rows_are_drawn() {
        assert_eq!(list().visible(px(0.), VIEWPORT), 0..4);
        assert_eq!(list().visible(px(35.), VIEWPORT), 2..7);
        assert_eq!(List::new(px(5.)).visible(px(0.), VIEWPORT), 0..0);
    }

    #[test]
    fn a_row_is_revealed_with_its_heading() {
        let list = list();
        assert_eq!(list.reveal(1, px(80.), VIEWPORT), px(0.));
        assert_eq!(list.reveal(2, px(10.), VIEWPORT), px(10.));
        assert_eq!(list.reveal(8, px(0.), VIEWPORT), px(60.));
        assert_eq!(list.reveal(21, px(0.), VIEWPORT), list.height() - VIEWPORT);
        assert_eq!(list.center(1, VIEWPORT), px(5.));
    }

    #[test]
    fn a_lost_selection_goes_to_the_next_row() {
        assert_eq!(list().nearest(11), Some(12));
        assert_eq!(list().nearest(99), Some(21));
        assert_eq!(List::default().nearest(3), None);
    }
}
