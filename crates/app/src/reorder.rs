//! Moving something in a row or a column with the mouse.
//!
//! The thing follows the pointer, and the others make room when its middle passes the middle of
//! a neighbour.

use gpui::{Pixels, Point, px};

/// How far the pointer moves before a press becomes a drag.
const START: Pixels = px(4.);
/// How far something can be pulled past the first or the last place.
const STRETCH: f32 = 60.;

pub fn is_drag(moved: Point<Pixels>) -> bool {
    moved.x.abs().max(moved.y.abs()) >= START
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reorder<K> {
    pub key: K,
    /// Where it was, and where it would go now.
    pub from: usize,
    pub to: usize,
    /// How far the pointer has gone since the press.
    pub moved: Pixels,
    pub pressed_at: Pixels,
    pub started: bool,
}

impl<K> Reorder<K> {
    pub fn press(key: K, index: usize, pointer: Pixels) -> Self {
        Self {
            key,
            from: index,
            to: index,
            moved: px(0.),
            pressed_at: pointer,
            started: false,
        }
    }

    /// Follows the pointer. `sizes` are the lengths of the things in their first order.
    pub fn follow(&mut self, pointer: Pixels, sizes: &[Pixels], gap: Pixels) {
        self.moved = pointer - self.pressed_at;
        self.started |= self.moved.abs() >= START;
        if self.started {
            let start = starts(sizes, gap)[self.from] + self.moved;
            self.to = place(sizes, gap, self.from, self.to, start);
        }
    }

    /// Where to draw the start of the thing. It resists past both ends.
    pub fn position(&self, sizes: &[Pixels], gap: Pixels) -> Pixels {
        let past = self.past(sizes, gap);
        let resisting = stretched(past.abs()) * past.signum();
        starts(sizes, gap)[self.from] + self.moved - past + resisting
    }

    /// How far it is pulled before the first place, below zero, or after the last one.
    pub fn past(&self, sizes: &[Pixels], gap: Pixels) -> Pixels {
        let wanted = starts(sizes, gap)[self.from] + self.moved;
        let last = starts(sizes, gap).last().copied().unwrap_or_default()
            + sizes.last().copied().unwrap_or_default()
            - sizes[self.from];
        wanted - wanted.min(last).max(px(0.))
    }

    /// The order on screen during the drag: the first index of what is at each place.
    pub fn order(&self, count: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..count).collect();
        if self.started && self.from < count {
            let index = order.remove(self.from);
            order.insert(self.to.min(count - 1), index);
        }
        order
    }
}

fn stretched(distance: Pixels) -> Pixels {
    px(STRETCH * (1. - (-distance.as_f32() / (STRETCH * 3.)).exp()))
}

/// Where each thing starts, one after the other.
pub fn starts(sizes: &[Pixels], gap: Pixels) -> Vec<Pixels> {
    let mut next = px(0.);
    let start = |size: &Pixels| {
        let start = next;
        next += *size + gap;
        start
    };
    sizes.iter().map(start).collect()
}

/// The place nearest to `start`. The place it has now counts as a little nearer than it is, so
/// that the thing does not shake between two.
fn place(sizes: &[Pixels], gap: Pixels, from: usize, now: usize, start: Pixels) -> usize {
    let hold = (sizes[from] * 0.1).min(px(8.)) * 2.;
    let mut others = sizes.to_vec();
    others.remove(from);
    // One more, for the place after the last of the others.
    others.push(px(0.));
    let distance = |(index, slot): (usize, Pixels)| {
        let bonus = if index == now { hold } else { px(0.) };
        (index, (start - slot).abs() - bonus)
    };
    let distances = starts(&others, gap).into_iter().enumerate().map(distance);
    let nearest = distances.min_by(|(_, one), (_, two)| one.as_f32().total_cmp(&two.as_f32()));
    nearest.map_or(now, |(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAP: Pixels = px(1.);

    fn drag(moves: &[f32]) -> Reorder<()> {
        let mut drag = Reorder::press((), 1, px(150.));
        for to in moves {
            drag.follow(px(150. + to), &[px(100.); 4], GAP);
        }
        drag
    }

    #[test]
    fn a_small_move_is_still_a_click() {
        assert!(!drag(&[3.]).started);
        assert!(drag(&[3., -5., 1.]).started, "a drag stays a drag");
    }

    #[test]
    fn neighbours_swap_at_the_middle() {
        assert_eq!(drag(&[40.]).to, 1);
        assert_eq!(drag(&[65.]).to, 2);
        assert_eq!(drag(&[170.]).to, 3);
        assert_eq!(drag(&[-65.]).to, 0);
        assert_eq!(drag(&[900.]).to, 3);
    }

    #[test]
    fn a_swap_does_not_shake() {
        assert_eq!(drag(&[65., 49.]).to, 2);
        assert_eq!(drag(&[65., 35.]).to, 1);
    }

    #[test]
    fn the_order_follows_the_drag() {
        assert_eq!(drag(&[65.]).order(4), [0, 2, 1, 3]);
        assert_eq!(drag(&[0.]).order(4), [0, 1, 2, 3]);
    }

    #[test]
    fn the_ends_resist() {
        let sizes = [px(100.); 4];
        assert_eq!(drag(&[50.]).position(&sizes, GAP), px(151.));
        let past = drag(&[-500.]).position(&sizes, GAP);
        assert!(past < px(-40.) && past > px(-60.), "{past}");
        assert_eq!(drag(&[-500.]).past(&sizes, GAP), px(-399.));
        assert_eq!(drag(&[50.]).past(&sizes, GAP), px(0.));
    }
}
