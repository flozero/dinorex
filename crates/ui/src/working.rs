//! What a tab shows on its right while its program works: three dots, or how far it is.

use crate::ticks::ticks;
use gpui::{
    App, ElementId, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, RenderOnce, Styled,
    Window, canvas, div, point, px,
};
use std::time::Duration;

const DOT: Pixels = px(3.5);
const GAP: Pixels = px(2.);
const PERIOD: f32 = 1.2;
const OFFSET: f32 = 0.2;
const FRAME: Duration = Duration::from_millis(66);
const PIE: Pixels = px(12.);

/// `progress` goes from 0 to 100.
pub fn working(id: impl Into<ElementId>, progress: Option<u8>, color: Hsla) -> Working {
    Working {
        id: id.into(),
        progress,
        color,
    }
}

#[derive(IntoElement)]
pub struct Working {
    id: ElementId,
    progress: Option<u8>,
    color: Hsla,
}

/// Each dot lights up for half of the period, one after the other.
fn dot_opacity(seconds: f32, index: usize) -> f32 {
    const LOW: f32 = 0.3;
    const HIGH: f32 = 0.85;
    let phase = (seconds - index as f32 * OFFSET) % PERIOD / PERIOD;
    if !(0. ..0.5).contains(&phase) {
        return LOW;
    }
    LOW + (HIGH - LOW) * (phase * 2. * std::f32::consts::PI).sin()
}

impl RenderOnce for Working {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color;
        let place = div().flex().items_center().justify_center();
        if let Some(progress) = self.progress {
            return place.child(pie(f32::from(progress.min(100)) / 100., color));
        }
        let seconds = ticks(self.id, FRAME, window, cx).as_secs_f32();
        place.gap(GAP).children((0..3).map(|index| {
            div()
                .size(DOT)
                .rounded_full()
                .bg(color.opacity(dot_opacity(seconds, index)))
        }))
    }
}

fn pie(share: f32, color: Hsla) -> impl IntoElement {
    let slice = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            if share <= 0. {
                return;
            }
            let center = bounds.center();
            let radius = bounds.size.width / 2.;
            let at = |turn: f32| {
                let angle = turn * std::f32::consts::TAU;
                center + point(radius * angle.sin(), radius * -angle.cos())
            };
            let mut path = PathBuilder::fill();
            path.move_to(center);
            const STEPS: usize = 48;
            for step in 0..=STEPS {
                path.line_to(at(share * step as f32 / STEPS as f32));
            }
            path.close();
            match path.build() {
                Ok(path) => window.paint_path(path, color.opacity(0.85)),
                Err(error) => eprintln!("progress not drawn: {error}"),
            }
        },
    );
    div()
        .size(PIE)
        .p(px(2.))
        .rounded_full()
        .border_1()
        .border_color(color.opacity(0.5))
        .child(slice.size_full())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_light_up_one_after_the_other() {
        assert!(dot_opacity(0.3, 0) > 0.8);
        assert!(dot_opacity(0.5, 1) > dot_opacity(0.5, 0));
        assert_eq!(dot_opacity(0.9, 0), 0.3);
        assert_eq!(dot_opacity(0.1, 2), 0.3, "not its turn yet");
    }
}
