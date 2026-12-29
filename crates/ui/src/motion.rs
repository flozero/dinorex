//! How long things move, and along which curve.
//!
//! Use a preset with `gpui_base::motion::transition`. Under reduced motion,
//! moves jump to their end and fades still play.

use crate::AnimationStyle;
use gpui::{SpringConfig, sampled_easing};
use gpui_base::animation::cubic_bezier;
use gpui_base::motion::{ReducedMotion, Spring, Transition};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Hover,
    PaneHeaderButton,
    /// A pane that opens or closes.
    PaneSplit,
    PaneZoom,
    /// Panes that change places or sizes.
    PaneMove,
    /// A floating pane that goes to its capsule, or comes back.
    PaneMinimize,
    /// The Quick Terminal that slides from its edge, or goes back.
    QuickTerminal,
    /// Tabs that move or change width.
    TabGeometry,
    /// The tabs of the session that leaves the bar, then those of the next one.
    TabsOut,
    TabsIn,
    PopupIn,
    PopupOut,
    /// The tabs of the sidebar give their place to the activity, or take it back.
    ActivityFade,
    NoticeIn,
    NoticeReplace,
    NoticeOut,
    SidebarFold,
    /// A chevron that turns.
    Chevron,
    /// The filter of the sidebar that opens.
    Filter,
    /// The shortcut of a tab, while its modifiers are held.
    Shortcut,
    /// The find bar that moves off the text it found.
    FindBar,
}

impl Motion {
    pub fn transition(self, style: AnimationStyle) -> Transition {
        let duration = self.duration();
        if self.is_fade() {
            return Transition::new(duration)
                .ease(swift())
                .reduced_motion(ReducedMotion::Continue);
        }
        match (style, self) {
            (AnimationStyle::Off, _) => Transition::new(Duration::ZERO),
            (AnimationStyle::Natural, _) => {
                let (settled, easing) = sampled_easing(natural_spring(duration), 0.001);
                Transition::new(settled).ease(easing)
            }
            (AnimationStyle::Snappy, Self::TabGeometry) => {
                Transition::new(duration).ease(critically_damped)
            }
            (AnimationStyle::Snappy, _) => Transition::new(duration).ease(swift()),
        }
    }

    pub(crate) fn duration(self) -> Duration {
        Duration::from_millis(match self {
            Self::Hover => 140,
            Self::PaneHeaderButton | Self::Shortcut => 70,
            Self::PaneSplit | Self::QuickTerminal => 180,
            Self::PaneZoom | Self::PaneMove => 300,
            Self::PaneMinimize => 240,
            Self::TabGeometry => 280,
            Self::TabsOut => 120,
            Self::TabsIn => 200,
            Self::PopupIn => 120,
            Self::PopupOut => 100,
            Self::ActivityFade => 340,
            Self::NoticeIn => 300,
            Self::NoticeReplace => 380,
            Self::NoticeOut => 210,
            Self::SidebarFold | Self::Filter => 300,
            Self::Chevron | Self::FindBar => 180,
        })
    }

    fn is_fade(self) -> bool {
        matches!(
            self,
            Self::Hover
                | Self::PaneHeaderButton
                | Self::Shortcut
                | Self::PopupIn
                | Self::PopupOut
                | Self::ActivityFade
        )
    }

    /// Sidebar rows that change place. For `gpui_base::motion::spring`.
    pub fn sidebar_rows(style: AnimationStyle) -> Spring {
        // Stiffness 520 and damping 46, written as a period and a ratio.
        let spring = Spring::new(Duration::from_millis(276)).with_epsilon(0.1);
        match style {
            AnimationStyle::Snappy => spring,
            AnimationStyle::Natural => spring.with_damping(NATURAL_DAMPING),
            AnimationStyle::Off => spring.with_travel(false),
        }
    }
}

/// Below 1 the spring goes past its target. The value of the Mac app is not known.
const NATURAL_DAMPING: f32 = 0.75;

/// A bouncing spring that first reaches its target after about `duration`.
fn natural_spring(duration: Duration) -> SpringConfig {
    let frequency = std::f32::consts::PI / duration.as_secs_f32();
    let damping = 2. * NATURAL_DAMPING * frequency;
    SpringConfig::new(frequency * frequency, damping, 1.)
}

fn swift() -> impl Fn(f32) -> f32 {
    cubic_bezier(0.2, 0.9, 0.3, 1.)
}

fn critically_damped(progress: f32) -> f32 {
    if progress >= 1. {
        return 1.;
    }
    let decay = 9.2 * progress;
    1. - (1. + decay) * (-decay).exp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_start_at_0_and_end_at_1() {
        let swift = swift();
        for curve in [&swift as &dyn Fn(f32) -> f32, &critically_damped] {
            assert!(curve(0.).abs() < 0.001);
            assert!((curve(1.) - 1.).abs() < 0.001);
            assert!(curve(0.3) > 0.6, "most of the way is done early");
        }
    }

    #[test]
    fn only_the_natural_spring_goes_past_its_target() {
        let (_, natural) = sampled_easing(natural_spring(Duration::from_millis(180)), 0.001);
        let mut highest = 0f32;
        for step in 0..=100 {
            let progress = step as f32 / 100.;
            highest = highest.max(natural(progress));
            assert!(critically_damped(progress) <= 1.);
        }
        assert!((1.01..1.1).contains(&highest), "{highest}");
    }
}
