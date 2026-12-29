//! What is under the panes of a floating layer: one fill and one shadow, that become a capsule
//! when the layer is minimized. It goes from place to place with its panes.

use super::layers::{self, Layers};
use super::motion::{Target, smooth};
use super::places::{Places, Sizes};
use dinorex_ui::{Metrics, MinimizedCorner};
use gpui::{Bounds, Pixels, Point, Size, point, px, size};
use gpui_base::motion::Interpolate;
use rex_client::{BlockId, LayerId};
use std::collections::HashMap;

/// A floating pane opens from this share of its size, and closes to it.
const OPENS_FROM: f32 = 0.94;

/// Where the capsules are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub corner: MinimizedCorner,
    /// How far the pointer has carried them.
    pub carried: Point<Pixels>,
}

/// Where a floating layer goes.
#[derive(Clone, Debug, PartialEq)]
pub struct FloatPlace {
    pub id: LayerId,
    /// The capsule, when it is minimized.
    pub bounds: Bounds<Pixels>,
    pub radius: Pixels,
    pub is_minimized: bool,
    pub places: Places,
    /// The same with the sizes that the contents take. See `Target::content_area`.
    pub contents: Places,
}

impl FloatPlace {
    pub fn all(
        layers: &Layers,
        row: Row,
        area: Size<Pixels>,
        content_area: Size<Pixels>,
        metrics: &Metrics,
    ) -> Vec<Self> {
        let sizes = Sizes {
            gap: px(0.),
            ..Sizes::from(*metrics)
        };
        let minimized = layers.floats.iter().filter(|float| float.is_minimized);
        let capsules = layers::capsules(minimized.count(), row.corner, area, metrics);
        let mut capsules = capsules.into_iter();
        let mut all = Vec::new();
        for float in &layers.floats {
            let place = |area| layers::place(float.bounds, area, metrics.pane_min);
            let mut bounds = place(area);
            let mut places = Places::new(&float.layout, bounds.size, sizes);
            let mut radius = metrics.floating_radius;
            if float.is_minimized
                && let Some(capsule) = capsules.next()
            {
                bounds = Bounds::new(capsule.origin + row.carried, capsule.size);
                places = Places::new(&float.layout, capsule.size, Sizes::NONE);
                radius = capsule.size.height / 2.;
            }
            all.push(Self {
                id: float.id.clone(),
                bounds,
                radius,
                is_minimized: float.is_minimized,
                places: places.from(bounds.origin),
                contents: Places::new(&float.layout, place(content_area).size, sizes),
            });
        }
        all
    }

    pub fn has(&self, block: &BlockId) -> bool {
        self.places.of(block).is_some()
    }

    fn surface(&self) -> Surface {
        Surface {
            bounds: self.bounds,
            radius: self.radius,
            opacity: 1.,
            capsule: if self.is_minimized { 1. } else { 0. },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub bounds: Bounds<Pixels>,
    pub radius: Pixels,
    pub opacity: f32,
    /// How much it is a capsule: 0 is a pane.
    pub capsule: f32,
}

/// What to draw under the panes of this level.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceFrame {
    pub layer: LayerId,
    pub surface: Surface,
    pub level: u16,
    pub is_leaving: bool,
}

#[derive(Clone, Debug)]
pub struct SurfaceStep {
    pub layer: LayerId,
    from: Surface,
    to: Surface,
    level: u16,
    is_leaving: bool,
}

impl SurfaceStep {
    pub fn at(&self, progress: f32) -> SurfaceFrame {
        let (from, to) = (&self.from, &self.to);
        let mut bounds = from.bounds.interpolate(&to.bounds, progress);
        // A spring goes past its end.
        bounds.size = bounds.size.max(&Size::default());
        let done = smooth(progress);
        SurfaceFrame {
            layer: self.layer.clone(),
            surface: Surface {
                bounds,
                radius: from.radius.interpolate(&to.radius, done),
                opacity: from.opacity.interpolate(&to.opacity, done),
                capsule: from.capsule.interpolate(&to.capsule, done),
            },
            level: self.level,
            is_leaving: self.is_leaving,
        }
    }
}

/// The surfaces of a target, at rest.
pub fn settled(target: &Target) -> Vec<SurfaceFrame> {
    let mut frames = Vec::new();
    for (index, float) in target.floats.iter().enumerate() {
        frames.push(SurfaceFrame {
            layer: float.id.clone(),
            surface: target.surface(float),
            level: target.level_of(index),
            is_leaving: false,
        });
    }
    frames
}

/// The way from what is on screen `now` to another target. `panes` are the places of the panes
/// now: a pane that starts to float takes its surface with it.
pub fn steps(
    now: &HashMap<LayerId, Surface>,
    panes: impl Fn(&BlockId) -> Option<Bounds<Pixels>>,
    old: &Target,
    new: &Target,
) -> Vec<SurfaceStep> {
    let mut steps = Vec::new();
    for (index, float) in new.floats.iter().enumerate() {
        let to = new.surface(float);
        let first = float.places.panes.first();
        let floated = first.and_then(|(block, _)| panes(block));
        let from = match (now.get(&float.id), floated) {
            (Some(now), _) => *now,
            (None, Some(bounds)) => Surface {
                bounds,
                opacity: 0.,
                ..to
            },
            (None, None) => to.closed(),
        };
        steps.push(SurfaceStep {
            layer: float.id.clone(),
            from,
            to,
            level: new.level_of(index).max(old.level_of_layer(&float.id)),
            is_leaving: false,
        });
    }
    for (index, float) in old.floats.iter().enumerate() {
        if new.floats.iter().any(|other| other.id == float.id) {
            continue;
        }
        let Some(from) = now.get(&float.id).copied() else {
            continue;
        };
        let first = float.places.panes.first();
        let docked = first.and_then(|(block, _)| new.place_of(block));
        let to = match docked {
            Some(bounds) => Surface {
                bounds,
                opacity: 0.,
                ..from
            },
            None => from.closed(),
        };
        steps.push(SurfaceStep {
            layer: float.id.clone(),
            from,
            to,
            level: old.level_of(index),
            is_leaving: true,
        });
    }
    steps
}

impl Surface {
    /// Before it opens, or once it has closed.
    fn closed(self) -> Self {
        Self {
            bounds: closed(self.bounds),
            opacity: 0.,
            ..self
        }
    }
}

/// The place of a floating pane before it opens, or once it has closed.
pub fn closed(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    let Size { width, height } = bounds.size;
    let size = size(width * OPENS_FROM, height * OPENS_FROM);
    let margin = point((width - size.width) / 2., (height - size.height) / 2.);
    Bounds::new(bounds.origin + margin, size)
}

impl Target {
    /// A zoomed pane that is alone in its layer takes its surface with it.
    fn surface(&self, float: &FloatPlace) -> Surface {
        let mut surface = float.surface();
        let is_alone = float.places.panes.len() == 1;
        if is_alone && self.front.as_ref().is_some_and(|front| float.has(front)) {
            surface.bounds = Bounds::new(Point::default(), self.area);
        }
        surface
    }
}
