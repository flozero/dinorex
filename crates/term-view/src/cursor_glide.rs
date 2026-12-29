//! A cursor that slides from one cell to the next, instead of jumping. Off by default. The end of its
//! trail does the same, slower.

use std::time::{Duration, Instant};

pub const LASTS: Duration = Duration::from_millis(90);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    column: f32,
    row: f32,
}

pub struct CursorGlide {
    lasts: Duration,
    /// Where the cursor is going, and the first line of the view then.
    to: Option<(Place, f64)>,
    from: Option<(Place, Instant)>,
}

impl CursorGlide {
    pub fn lasting(lasts: Duration) -> Self {
        Self {
            lasts,
            to: None,
            from: None,
        }
    }

    /// How far the cursor is from its cell now, in cells. `top` is the first line of the view.
    pub fn step(&mut self, column: u16, row: u16, top: f64, now: Instant) -> (f32, f32) {
        let to = Place {
            column: f32::from(column),
            row: f32::from(row),
        };
        let before = self.to.replace((to, top));
        if let Some((last, last_top)) = before
            && last != to
        {
            // The text has moved with the view: only the place on screen has changed.
            let has_scrolled = last_top != top && last.row != to.row;
            self.from = (!has_scrolled).then(|| (self.place(last, now), now));
        }
        let place = self.place(to, now);
        if place == to {
            self.from = None;
        }
        (place.column - to.column, place.row - to.row)
    }

    /// It starts where it is, also in the middle of a slide.
    fn place(&self, to: Place, now: Instant) -> Place {
        let Some((from, start)) = self.from else {
            return to;
        };
        let time = (now - start).as_secs_f32() / self.lasts.as_secs_f32();
        let left = (1.0 - time).max(0.0).powi(3);
        Place {
            column: to.column + (from.column - to.column) * left,
            row: to.row + (from.row - to.row) * left,
        }
    }

    /// Only by the clock: a program can hide the cursor on its way, and nobody asks for its place.
    pub fn is_moving(&self, now: Instant) -> bool {
        self.from.is_some_and(|(_, start)| now - start < self.lasts)
    }

    /// The next place is reached at once.
    pub fn stop(&mut self) {
        *self = Self::lasting(self.lasts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_slides_and_stops() {
        let (mut glide, start) = (CursorGlide::lasting(LASTS), Instant::now());
        assert_eq!(glide.step(3, 5, 0.0, start), (0.0, 0.0));
        assert_eq!(glide.step(7, 5, 0.0, start), (-4.0, 0.0));
        let half = glide.step(7, 5, 0.0, start + LASTS / 2);
        assert!(half.0 > -4.0 && half.0 < 0.0 && half.1 == 0.0);
        assert!(glide.is_moving(start + LASTS / 2));
        assert_eq!(glide.step(7, 5, 0.0, start + LASTS), (0.0, 0.0));
        assert!(!glide.is_moving(start + LASTS));
    }

    #[test]
    fn a_cursor_hidden_on_its_way_stops() {
        let (mut glide, start) = (CursorGlide::lasting(LASTS), Instant::now());
        glide.step(0, 0, 0.0, start);
        glide.step(8, 0, 0.0, start);
        assert!(!glide.is_moving(start + LASTS));
    }

    #[test]
    fn another_move_starts_from_where_it_is() {
        let (mut glide, start) = (CursorGlide::lasting(LASTS), Instant::now());
        glide.step(0, 0, 0.0, start);
        glide.step(8, 0, 0.0, start);
        let now = start + LASTS / 3;
        let (left, _) = glide.step(8, 0, 0.0, now);
        let (again, down) = glide.step(8, 2, 0.0, now);
        assert_eq!((again, down), (left, -2.0));
    }

    #[test]
    fn a_view_that_scrolls_takes_the_cursor_along() {
        let (mut glide, start) = (CursorGlide::lasting(LASTS), Instant::now());
        glide.step(4, 9, 0.0, start);
        assert_eq!(glide.step(4, 6, 3.0, start), (0.0, 0.0));
        // At the bottom of the screen, a new prompt.
        assert_eq!(glide.step(1, 6, 4.0, start), (3.0, 0.0));
    }
}
