//! What a cursor leaves behind when it jumps. Off by default.

use dinorex_ui::CursorTrail;
use gpui::{
    Bounds, Hsla, PathBuilder, Pixels, Point, Window, linear_color_stop, linear_gradient, size,
};
use std::time::Duration;

pub const LASTS: Duration = Duration::from_millis(280);
const OPACITY: f32 = 0.6;
/// How large the end of a comet is, as a part of the cursor.
const TIP: f32 = 0.2;

/// Paints from where the cursor was to where it is. `cells` is how far that is: one cell is a letter
/// typed, and has none.
pub fn paint(
    trail: CursorTrail,
    from: Bounds<Pixels>,
    to: Bounds<Pixels>,
    cells: f32,
    color: Hsla,
    window: &mut Window,
) {
    let opacity = OPACITY * (cells - 1.).clamp(0., 1.);
    if trail == CursorTrail::Off || opacity == 0. {
        return;
    }
    let color = color.opacity(opacity);
    let (tail, fill) = match trail {
        CursorTrail::Comet => {
            let tip = size(from.size.width * TIP, from.size.height * TIP);
            let tail = Bounds::centered_at(from.center(), tip);
            let way = to.center() - from.center();
            let angle = way.x.as_f32().atan2(-way.y.as_f32()).to_degrees();
            let clear = linear_color_stop(color.opacity(0.), 0.);
            let fill = linear_gradient(angle.rem_euclid(360.), clear, linear_color_stop(color, 1.));
            (tail, fill)
        }
        _ => (from, color.into()),
    };
    let mut path = PathBuilder::fill();
    path.add_polygon(&around(tail, to), true);
    if let Ok(path) = path.build() {
        window.paint_layer(|window| window.paint_path(path, fill));
    }
}

/// The smallest shape without a hollow that has both.
fn around(one: Bounds<Pixels>, other: Bounds<Pixels>) -> Vec<Point<Pixels>> {
    let corners = |shape: Bounds<Pixels>| {
        [
            shape.origin,
            shape.top_right(),
            shape.bottom_right(),
            shape.bottom_left(),
        ]
    };
    let mut all = [corners(one), corners(other)].concat();
    all.sort_by(|a, b| a.x.cmp(&b.x).then(a.y.cmp(&b.y)));
    let mut shape = half(all.iter());
    shape.extend(half(all.iter().rev()));
    shape
}

/// One side of it, from the first point to the one before the last.
fn half<'a>(points: impl Iterator<Item = &'a Point<Pixels>>) -> Vec<Point<Pixels>> {
    let mut side: Vec<Point<Pixels>> = Vec::new();
    for &point in points {
        while let [.., before, last] = side[..] {
            let (way, next) = (last - before, point - last);
            if way.x.as_f32() * next.y.as_f32() > way.y.as_f32() * next.x.as_f32() {
                break;
            }
            side.pop();
        }
        side.push(point);
    }
    side.pop();
    side
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    fn cell(x: f32, y: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(1.), px(2.)))
    }

    #[test]
    fn the_trail_goes_around_both_places() {
        let points = |shape: Vec<Point<Pixels>>| -> Vec<(f32, f32)> {
            shape
                .iter()
                .map(|point| (point.x.as_f32(), point.y.as_f32()))
                .collect()
        };
        let straight = points(around(cell(0., 0.), cell(8., 0.)));
        assert_eq!(straight, [(0., 0.), (9., 0.), (9., 2.), (0., 2.)]);
        let across = points(around(cell(0., 0.), cell(8., 6.)));
        let expected = [(0., 0.), (1., 0.), (9., 6.), (9., 8.), (8., 8.), (0., 2.)];
        assert_eq!(across, expected);
    }
}
