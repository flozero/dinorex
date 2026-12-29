//! How the panes of a tab go from one layout to the next.
//!
//! The content of a pane has one size for the whole motion, the larger of the two ends, and the
//! frame around it uncovers or covers it. So a terminal changes size once, never on the way.

use super::layers::Layers;
use super::places::{Divider, Places, Sizes};
use super::surface::{self, FloatPlace, Row, Surface, SurfaceFrame, SurfaceStep};
use dinorex_ui::{AnimationStyle, Metrics, Motion};
use gpui::{App, Bounds, Pixels, Point, Size, Window, point, px, size};
use gpui_base::motion::{Interpolate, MotionStatus, TransitionState};
use rex_client::{BlockId, Content, Direction, LayerId, Node, Toward};
use std::collections::HashMap;

/// A pane that opens or closes is never thinner: it fades instead.
const THINNEST: Pixels = px(32.);

/// Panes are drawn from the lowest level to the highest one, floating layers from this one on.
const FLOATS: u16 = 10;
const CAPSULES: u16 = 1000;
const FRONT: u16 = 2000;
/// Over the surface of its layer.
const FRONT_PANE: u16 = 3000;

/// Where the panes of a tab must be.
#[derive(Clone, Debug)]
pub struct Target {
    pub layers: Layers,
    pub area: Size<Pixels>,
    /// The places of the layout, without zoom.
    pub places: Places,
    /// The same, in the area the content must be ready for.
    pub contents: Places,
    pub content_area: Size<Pixels>,
    /// The zoomed pane of the layout, behind the floating ones.
    pub zoomed: Option<BlockId>,
    /// The zoomed floating pane, in front of everything.
    pub front: Option<BlockId>,
    /// From back to front.
    pub floats: Vec<FloatPlace>,
}

impl Target {
    pub fn new(
        layers: &Layers,
        row: Row,
        area: Size<Pixels>,
        content_area: Size<Pixels>,
        metrics: &Metrics,
    ) -> Self {
        let sizes = Sizes::from(*metrics);
        let places = |area| {
            let places = layers.tiled.as_ref();
            places.map_or_else(Places::default, |layout| Places::new(layout, area, sizes))
        };
        Self {
            layers: layers.clone(),
            area,
            places: places(area),
            contents: places(content_area),
            content_area,
            zoomed: None,
            front: None,
            floats: FloatPlace::all(layers, row, area, content_area, metrics),
        }
    }

    fn is_like(&self, other: &Self) -> bool {
        self.places.panes == other.places.panes
            && self.contents.panes == other.contents.panes
            && self.zoomed == other.zoomed
            && self.front == other.front
            && self.area == other.area
            && self.floats == other.floats
    }

    fn pose(&self, block: &BlockId) -> Option<Pose> {
        let whole = Bounds::new(Point::default(), self.area);
        let pose = |rect, content, shown| Pose {
            rect,
            content,
            opacity: if shown { 1. } else { 0. },
            content_opacity: 1.,
        };
        if self.front.as_ref() == Some(block) {
            return Some(pose(whole, self.content_area, true));
        }
        if let Some(float) = self.float_of(block) {
            let content = float.contents.of(block)?.size;
            return Some(pose(float.places.of(block)?, content, !float.is_minimized));
        }
        if self.zoomed.as_ref() == Some(block) {
            return Some(pose(whole, self.content_area, true));
        }
        let content = self.contents.of(block)?.size;
        Some(pose(self.places.of(block)?, content, self.zoomed.is_none()))
    }

    /// Without zoom.
    pub fn place_of(&self, block: &BlockId) -> Option<Bounds<Pixels>> {
        let float = self.floats.iter().find_map(|float| float.places.of(block));
        float.or_else(|| self.places.of(block))
    }

    pub fn float_of(&self, block: &BlockId) -> Option<&FloatPlace> {
        self.floats.iter().find(|float| float.has(block))
    }

    /// Every divider that shows. The ones of a layer are drawn with it.
    pub fn dividers(&self) -> impl Iterator<Item = (Option<&FloatPlace>, &Divider)> {
        let tiled = self
            .places
            .dividers
            .iter()
            .filter(|_| self.zoomed.is_none());
        let floats = self.floats.iter().filter(|float| !float.is_minimized);
        let floats = floats.flat_map(|float| {
            let dividers = float.places.dividers.iter();
            dividers.map(move |divider| (Some(float), divider))
        });
        tiled.map(|divider| (None, divider)).chain(floats)
    }

    fn blocks(&self) -> impl Iterator<Item = &BlockId> {
        let floats = self.floats.iter().flat_map(|float| &float.places.panes);
        self.places
            .panes
            .iter()
            .chain(floats)
            .map(|(block, _)| block)
    }

    fn level(&self, block: &BlockId) -> u16 {
        if self.front.as_ref() == Some(block) {
            return FRONT_PANE;
        }
        match self.float_of(block) {
            Some(float) => self.level_of_layer(&float.id),
            None if self.zoomed.as_ref() == Some(block) => 2,
            None => 1,
        }
    }

    /// Of the floating layer at that place in `floats`.
    pub fn level_of(&self, index: usize) -> u16 {
        let float = &self.floats[index];
        let is_front = self.front.as_ref().is_some_and(|front| float.has(front));
        let level = match float.is_minimized {
            true => CAPSULES,
            false if is_front && float.places.panes.len() == 1 => FRONT,
            false => FLOATS,
        };
        level + index as u16
    }

    pub fn level_of_layer(&self, layer: &LayerId) -> u16 {
        let index = self.floats.iter().position(|float| float.id == *layer);
        index.map_or(0, |index| self.level_of(index))
    }

    fn rename(&mut self, old: &BlockId, new: &BlockId) {
        let mut places = vec![&mut self.places, &mut self.contents];
        for float in &mut self.floats {
            places.extend([&mut float.places, &mut float.contents]);
        }
        for (block, _) in places.into_iter().flat_map(|places| &mut places.panes) {
            if block == old {
                *block = new.clone();
            }
        }
        for zoomed in [&mut self.zoomed, &mut self.front] {
            if zoomed.as_ref() == Some(old) {
                *zoomed = Some(new.clone());
            }
        }
    }
}

/// A pane at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    rect: Bounds<Pixels>,
    content: Size<Pixels>,
    opacity: f32,
    content_opacity: f32,
}

/// What to draw for a pane.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneFrame {
    pub block: BlockId,
    pub bounds: Bounds<Pixels>,
    /// The size of the header and the terminal together. `bounds` cuts what is over.
    pub content: Size<Pixels>,
    pub header_width: Pixels,
    pub opacity: f32,
    pub content_opacity: f32,
    pub leaving: bool,
    /// The floating layer it is in.
    pub layer: Option<LayerId>,
    /// The frames are drawn in this order.
    pub level: u16,
}

/// What to draw for a tab.
#[derive(Clone, Debug, Default)]
pub struct Frames {
    pub panes: Vec<PaneFrame>,
    pub surfaces: Vec<SurfaceFrame>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Stays,
    /// Opens from this edge, or closes to it.
    Enters(Toward),
    Leaves(Toward),
    /// A floating pane closes in its place.
    Closes,
}

#[derive(Clone, Debug)]
struct Step {
    block: BlockId,
    role: Role,
    from: Pose,
    to: Pose,
    layer: Option<LayerId>,
    level: u16,
}

struct Plan {
    motion: Motion,
    clock: Option<TransitionState<f32>>,
    steps: Vec<Step>,
    surfaces: Vec<SurfaceStep>,
}

pub struct PaneMotion {
    target: Target,
    /// The panes on screen in the last frame, with the ones that leave.
    now: HashMap<BlockId, Pose>,
    /// The same for the floating layers.
    surfaces: HashMap<LayerId, Surface>,
    plan: Option<Plan>,
}

impl PaneMotion {
    pub fn new(target: Target) -> Self {
        let mut motion = Self {
            target,
            now: HashMap::new(),
            surfaces: HashMap::new(),
            plan: None,
        };
        motion.settle();
        motion
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    pub fn is_moving(&self) -> bool {
        self.plan.is_some()
    }

    /// Whether the pane is drawn, be it to leave.
    pub fn has(&self, block: &BlockId) -> bool {
        self.now.contains_key(block)
    }

    /// Goes to another layout, from what is on screen now. A new area is taken at once: the
    /// window changes size, or the sidebar already moves.
    pub fn go_to(&mut self, target: Target, animate: bool) {
        self.adopt_layers(&target);
        if target.is_like(&self.target) {
            self.target = target;
            return;
        }
        let old = std::mem::replace(&mut self.target, target);
        let (area, content_area) = (self.target.area, self.target.content_area);
        if !animate || (old.area, old.content_area) != (area, content_area) {
            return self.settle();
        }
        let new = &self.target;
        let same_panes = old.blocks().count() == new.blocks().count()
            && old.blocks().all(|block| new.place_of(block).is_some());
        let same_zoom = old.zoomed == new.zoomed && old.front == new.front;
        let is_hidden = |target: &Target, id: &LayerId| {
            let mut floats = target.floats.iter();
            floats.any(|float| float.id == *id && float.is_minimized)
        };
        let same_capsules = new
            .floats
            .iter()
            .all(|float| float.is_minimized == is_hidden(&old, &float.id));
        let motion = match (same_panes, same_capsules, same_zoom) {
            (false, ..) => Motion::PaneSplit,
            (true, false, _) => Motion::PaneMinimize,
            (true, true, false) => Motion::PaneZoom,
            (true, true, true) => Motion::PaneMove,
        };
        let steps = self.steps(&old, motion);
        let now = |block: &BlockId| self.now.get(block).map(|pose| pose.rect);
        let surfaces = surface::steps(&self.surfaces, now, &old, &self.target);
        self.plan = Some(Plan {
            motion,
            clock: None,
            steps,
            surfaces,
        });
    }

    /// The server gave its id to a layer made here: it is the same layer, with the same panes.
    fn adopt_layers(&mut self, target: &Target) {
        for new in &target.floats {
            let is_known = |float: &FloatPlace| float.id == new.id;
            if self.target.floats.iter().any(is_known) {
                continue;
            }
            let mut blocks = new.places.panes.iter();
            let was = self.target.floats.iter_mut().find(|float| {
                let is_there = target.floats.iter().any(|other| other.id == float.id);
                !is_there && blocks.any(|(block, _)| float.has(block))
            });
            let Some(was) = was else { continue };
            let old = std::mem::replace(&mut was.id, new.id.clone());
            if let Some(surface) = self.surfaces.remove(&old) {
                self.surfaces.insert(new.id.clone(), surface);
            }
            let Some(plan) = &mut self.plan else { continue };
            let surfaces = plan.surfaces.iter_mut().map(|step| &mut step.layer);
            let panes = plan.steps.iter_mut().filter_map(|step| step.layer.as_mut());
            for layer in surfaces.chain(panes).filter(|layer| **layer == old) {
                *layer = new.id.clone();
            }
        }
    }

    fn settle(&mut self) {
        self.plan = None;
        let target = &self.target;
        let pose = |block: &BlockId| Some((block.clone(), target.pose(block)?));
        self.now = target.blocks().filter_map(pose).collect();
        let surfaces = surface::settled(target).into_iter();
        self.surfaces = surfaces.map(|frame| (frame.layer, frame.surface)).collect();
    }

    fn steps(&self, old: &Target, motion: Motion) -> Vec<Step> {
        let new = &self.target;
        let mut steps = Vec::new();
        for block in new.blocks() {
            let Some(to) = new.pose(block) else { continue };
            let beside = new
                .layers
                .layout_of(block)
                .and_then(|layout| beside(layout, block));
            let float = new.float_of(block);
            let (role, from) = match (self.now.get(block), beside) {
                (Some(now), _) => (Role::Stays, *now),
                (None, Some((edge, others))) => {
                    let rect = folded(to.rect, edge, edge_of(&others, edge, old));
                    let from = Pose {
                        rect,
                        content_opacity: 0.,
                        ..to
                    };
                    (Role::Enters(edge), from)
                }
                (None, None) if float.is_some() => (Role::Stays, to.closed()),
                (None, None) => (Role::Stays, to),
            };
            // What comes to the front, or leaves it, stays there on the way.
            let was = match old.place_of(block) {
                Some(_) if motion != Motion::PaneSplit => old.level(block),
                _ => 0,
            };
            steps.push(Step {
                block: block.clone(),
                role,
                from,
                to,
                layer: float.map(|float| float.id.clone()),
                level: new.level(block).max(was),
            });
        }
        for (block, now) in &self.now {
            if new.place_of(block).is_some() {
                continue;
            }
            let goes_on = self.plan.as_ref().and_then(|plan| {
                let is_it = |step: &&Step| step.block == *block;
                let step = plan.steps.iter().find(is_it)?;
                let is_leaving = matches!(step.role, Role::Leaves(_) | Role::Closes);
                is_leaving.then_some((step.role, step.to))
            });
            let float = old.float_of(block);
            let beside = old
                .layers
                .layout_of(block)
                .and_then(|layout| beside(layout, block));
            let (role, to) = match (goes_on, beside) {
                (Some(going), _) => going,
                (None, Some((edge, others))) => {
                    let to = Pose {
                        rect: folded(now.rect, edge, edge_of(&others, edge, new)),
                        content_opacity: 0.,
                        ..*now
                    };
                    (Role::Leaves(edge), to)
                }
                (None, None) if float.is_some() => (Role::Closes, now.closed()),
                (None, None) => continue,
            };
            steps.push(Step {
                block: block.clone(),
                role,
                from: *now,
                to,
                layer: float.map(|float| float.id.clone()),
                level: float.map_or(0, |float| old.level_of_layer(&float.id)),
            });
        }
        // Panes that leave are not in a set order: a stable one keeps the frames the same.
        steps.sort_by(|a, b| (a.level, &a.block).cmp(&(b.level, &b.block)));
        steps
    }

    /// The panes to draw now. Asks for the next frame while they move.
    pub fn frames(&mut self, style: AnimationStyle, window: &mut Window, cx: &mut App) -> Frames {
        if let Some(plan) = &mut self.plan {
            let transition = plan.motion.transition(style);
            let clock = plan.clock.get_or_insert_with(|| {
                let clock = TransitionState::default();
                clock.sample(0., transition.clone(), window, cx);
                clock
            });
            let progress = clock.sample(1., transition, window, cx);
            if progress.status != MotionStatus::Finished {
                return self.frames_at(progress.value);
            }
            self.settle();
        }
        let target = &self.target;
        let mut panes = Vec::new();
        for block in target.blocks() {
            let Some(pose) = target.pose(block).filter(|pose| pose.opacity > 0.) else {
                continue;
            };
            let layer = target.float_of(block).map(|float| float.id.clone());
            panes.push(frame(block, Role::Stays, pose, layer, target.level(block)));
        }
        Frames {
            panes,
            surfaces: surface::settled(target),
        }
    }

    fn frames_at(&mut self, progress: f32) -> Frames {
        let mut frames = Frames::default();
        let Some(plan) = &self.plan else {
            return frames;
        };
        for step in &plan.surfaces {
            let frame = step.at(progress);
            self.surfaces.insert(frame.layer.clone(), frame.surface);
            frames.surfaces.push(frame);
        }
        for step in &plan.steps {
            let pose = step.at(progress);
            self.now.insert(step.block.clone(), pose);
            let frame = frame(&step.block, step.role, pose, step.layer.clone(), step.level);
            if frame.opacity > 0. {
                frames.panes.push(frame);
            }
        }
        frames
    }

    /// The server gave its id to a pane made here: it goes on as the same pane.
    pub fn rename(&mut self, old: &BlockId, new: &BlockId) {
        self.target.rename(old, new);
        if let Some(pose) = self.now.remove(old) {
            self.now.insert(new.clone(), pose);
        }
        let steps = self.plan.iter_mut().flat_map(|plan| &mut plan.steps);
        for step in steps.filter(|step| step.block == *old) {
            step.block = new.clone();
        }
    }
}

impl Step {
    fn at(&self, progress: f32) -> Pose {
        let (from, to) = (&self.from, &self.to);
        let mut rect = from.rect.interpolate(&to.rect, progress);
        // A spring goes past its end.
        rect.size = rect.size.max(&Size::default());
        let done = smooth(progress);
        let content = match self.role {
            // From the size it has, also when this motion interrupts another one.
            Role::Stays => from.content.max(&to.content),
            Role::Enters(_) => to.content,
            Role::Leaves(_) | Role::Closes => from.content,
        };
        Pose {
            rect,
            content,
            opacity: fade(from.opacity, to.opacity, progress),
            content_opacity: from.content_opacity.interpolate(&to.content_opacity, done),
        }
    }
}

impl Pose {
    /// Of a floating pane before it opens, or once it has closed.
    fn closed(self) -> Self {
        Self {
            rect: surface::closed(self.rect),
            opacity: 0.,
            ..self
        }
    }
}

fn frame(block: &BlockId, role: Role, pose: Pose, layer: Option<LayerId>, level: u16) -> PaneFrame {
    let mut frame = PaneFrame {
        block: block.clone(),
        bounds: pose.rect,
        content: pose.content,
        header_width: pose.rect.size.width,
        opacity: pose.opacity,
        content_opacity: pose.content_opacity,
        leaving: matches!(role, Role::Leaves(_) | Role::Closes),
        layer,
        level,
    };
    if let Role::Enters(edge) | Role::Leaves(edge) = role {
        let full = thickness(pose.content, edge);
        let thin = thickness(pose.rect.size, edge);
        frame.header_width = pose.content.width;
        frame.bounds = attached(pose.rect, edge, thin.max(THINNEST.min(full)));
        frame.opacity *= (thin / THINNEST).min(1.);
    }
    frame
}

/// What hides does it in the first half, what comes back in the second one.
fn fade(from: f32, to: f32, progress: f32) -> f32 {
    let done = match to < from {
        true => progress * 2.,
        false => progress * 2. - 1.,
    };
    from + (to - from) * smooth(done)
}

pub fn smooth(progress: f32) -> f32 {
    let progress = progress.clamp(0., 1.);
    progress * progress * (3. - 2. * progress)
}

/// The edge a pane opens from, away from the panes it shares its split with.
fn beside<'a>(layout: &'a Node, block: &BlockId) -> Option<(Toward, Vec<&'a BlockId>)> {
    let Content::Split(split) = &layout.content else {
        return None;
    };
    let is_it = |node: &Node| matches!(&node.content, Content::Block(id) if id == block);
    let edges = match split.direction {
        Direction::Horizontal => (Toward::Left, Toward::Right),
        Direction::Vertical => (Toward::Up, Toward::Down),
    };
    if is_it(&split.before) {
        return Some((edges.0, split.after.blocks()));
    }
    if is_it(&split.after) {
        return Some((edges.1, split.before.blocks()));
    }
    beside(&split.before, block).or_else(|| beside(&split.after, block))
}

/// How far these panes go on that side.
fn edge_of(blocks: &[&BlockId], edge: Toward, target: &Target) -> Option<Pixels> {
    let rects = blocks.iter().filter_map(|block| target.place_of(block));
    let ends = rects.map(|rect| end(rect, edge));
    match edge {
        Toward::Left | Toward::Up => ends.reduce(Pixels::min),
        Toward::Right | Toward::Down => ends.reduce(Pixels::max),
    }
}

fn end(rect: Bounds<Pixels>, edge: Toward) -> Pixels {
    match edge {
        Toward::Left => rect.left(),
        Toward::Right => rect.right(),
        Toward::Up => rect.top(),
        Toward::Down => rect.bottom(),
    }
}

/// The pane with no thickness left, at that place, or against its own edge.
fn folded(rect: Bounds<Pixels>, edge: Toward, place: Option<Pixels>) -> Bounds<Pixels> {
    let place = place.unwrap_or(end(rect, edge));
    let Bounds { origin, size: full } = rect;
    match edge {
        Toward::Left | Toward::Right => {
            Bounds::new(point(place, origin.y), size(px(0.), full.height))
        }
        Toward::Up | Toward::Down => Bounds::new(point(origin.x, place), size(full.width, px(0.))),
    }
}

fn thickness(size: Size<Pixels>, edge: Toward) -> Pixels {
    match edge {
        Toward::Left | Toward::Right => size.width,
        Toward::Up | Toward::Down => size.height,
    }
}

/// The same pane with another thickness, still against its edge.
fn attached(rect: Bounds<Pixels>, edge: Toward, thickness: Pixels) -> Bounds<Pixels> {
    let Bounds { origin, size: full } = rect;
    match edge {
        Toward::Left => Bounds::new(origin, size(thickness, full.height)),
        Toward::Up => Bounds::new(origin, size(full.width, thickness)),
        Toward::Right => Bounds::new(
            point(rect.right() - thickness, origin.y),
            size(thickness, full.height),
        ),
        Toward::Down => Bounds::new(
            point(origin.x, rect.bottom() - thickness),
            size(full.width, thickness),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::super::layers::Float;
    use super::super::places::tests::{at, block, split, three};
    use super::*;
    use dinorex_ui::{Density, MinimizedCorner};
    use rex_client::Rect;

    const ROW: Row = Row {
        corner: MinimizedCorner::BottomRight,
        carried: point(px(0.), px(0.)),
    };

    fn metrics() -> Metrics {
        let mut metrics = Metrics::new(Density::Comfortable);
        metrics.pane_min = size(px(20.), px(10.));
        metrics
    }

    fn all(layers: &Layers) -> Target {
        let area = size(px(208.), px(108.));
        Target::new(layers, ROW, area, area, &metrics())
    }

    fn target(layout: Node, zoomed: Option<&str>) -> Target {
        let layers = Layers {
            tiled: Some(layout),
            floats: Vec::new(),
        };
        Target {
            zoomed: zoomed.map(BlockId::new),
            ..all(&layers)
        }
    }

    /// `a` in the layout, and `f` over it.
    fn floating(id: &str, is_minimized: bool) -> Layers {
        let float = Float {
            id: LayerId::new(id),
            layout: block("f"),
            bounds: Rect {
                x: 0.25,
                y: 0.5,
                w: 0.5,
                h: 0.5,
            },
            is_minimized,
        };
        Layers {
            tiled: Some(block("a")),
            floats: vec![float],
        }
    }

    fn find(frames: &Frames, name: &str) -> PaneFrame {
        let block = BlockId::new(name);
        let found = frames.panes.iter().find(|frame| frame.block == block);
        found.expect("a pane on screen").clone()
    }

    fn two() -> Node {
        split(
            "all",
            Direction::Horizontal,
            0.5,
            block("a"),
            block("right"),
        )
    }

    #[test]
    fn a_new_pane_opens_from_the_edge_with_its_content_at_its_last_size() {
        let mut motion = PaneMotion::new(target(block("a"), None));
        motion.go_to(target(two(), None), true);
        let start = motion.frames_at(0.);
        assert_eq!(find(&start, "a").bounds, at(0., 0., 208., 108.));
        assert_eq!(start.panes.len(), 1, "the new pane is not visible yet");

        for progress in [0.2, 0.5, 0.9] {
            let frames = motion.frames_at(progress);
            let (old, new) = (find(&frames, "a"), find(&frames, "right"));
            assert_eq!(new.content, size(px(100.), px(108.)));
            assert_eq!(new.bounds.right(), px(208.));
            assert_eq!(old.content, size(px(208.), px(108.)));
            assert!(old.bounds.right() <= new.bounds.left() || progress < 0.5);
        }
    }

    #[test]
    fn a_closed_pane_goes_back_to_its_edge_and_stays_until_the_end() {
        let mut motion = PaneMotion::new(target(two(), None));
        motion.go_to(target(block("a"), None), true);
        let middle = motion.frames_at(0.5);
        let closing = find(&middle, "right");
        assert!(closing.leaving);
        assert_eq!(closing.bounds, at(158., 0., 50., 108.));
        assert_eq!(closing.content, size(px(100.), px(108.)));
        assert_eq!(find(&middle, "a").content, size(px(208.), px(108.)));
        motion.settle();
        assert!(!motion.has(&BlockId::new("right")));
    }

    #[test]
    fn a_motion_that_changes_its_mind_starts_from_the_screen() {
        let mut motion = PaneMotion::new(target(two(), None));
        motion.go_to(target(block("a"), None), true);
        let before = find(&motion.frames_at(0.4), "a").bounds;
        // Closed and brought back, then closed again.
        motion.go_to(target(two(), None), true);
        assert_eq!(find(&motion.frames_at(0.), "a").bounds, before);
        motion.go_to(target(block("a"), None), true);
        assert_eq!(find(&motion.frames_at(0.), "a").bounds, before);
        assert!(find(&motion.frames_at(0.5), "right").leaving);
    }

    #[test]
    fn an_interrupted_pane_keeps_its_content_until_the_end() {
        let mut motion = PaneMotion::new(target(block("a"), None));
        motion.go_to(target(two(), None), true);
        motion.frames_at(0.6);
        motion.go_to(target(three(), None), true);
        let full = size(px(208.), px(108.));
        assert_eq!(find(&motion.frames_at(0.5), "a").content, full);
    }

    #[test]
    fn zoom_hides_the_others_first_and_shows_them_last() {
        let mut motion = PaneMotion::new(target(three(), None));
        motion.go_to(target(three(), Some("b")), true);
        let early = motion.frames_at(0.25);
        assert_eq!(find(&early, "a").opacity, 0.5);
        assert_eq!(find(&early, "b").content, size(px(208.), px(108.)));
        assert_eq!(early.panes.last().unwrap().block, BlockId::new("b"));
        assert_eq!(motion.frames_at(0.6).panes.len(), 1);

        motion.settle();
        motion.go_to(target(three(), None), true);
        assert_eq!(motion.frames_at(0.4).panes.len(), 1);
        assert_eq!(find(&motion.frames_at(0.75), "a").opacity, 0.5);
    }

    #[test]
    fn a_renamed_pane_does_not_move() {
        let mut motion = PaneMotion::new(target(block("a"), None));
        motion.go_to(target(two(), None), true);
        let before = find(&motion.frames_at(0.5), "right").bounds;
        let (old, new) = (BlockId::new("right"), BlockId::new("real"));
        motion.rename(&old, &new);
        let layout = split("all", Direction::Horizontal, 0.5, block("a"), block("real"));
        motion.go_to(target(layout, None), true);
        assert_eq!(find(&motion.frames_at(0.5), "real").bounds, before);
        assert!(!motion.has(&old));
    }

    #[test]
    fn a_new_area_is_taken_at_once() {
        let mut motion = PaneMotion::new(target(two(), None));
        let mut wider = target(two(), None);
        wider.area.width = px(300.);
        wider.contents = Places::default();
        motion.go_to(wider, true);
        assert!(!motion.is_moving());
    }

    #[test]
    fn a_floated_pane_leaves_its_place_with_its_surface() {
        let two = split("all", Direction::Horizontal, 0.5, block("a"), block("f"));
        let mut motion = PaneMotion::new(target(two, None));
        motion.go_to(all(&floating("l", false)), true);
        let start = motion.frames_at(0.);
        assert_eq!(find(&start, "f").bounds, at(108., 0., 100., 108.));
        assert_eq!(start.surfaces[0].surface.bounds, at(108., 0., 100., 108.));
        assert_eq!(start.surfaces[0].surface.opacity, 0.);
        let end = motion.frames_at(1.);
        assert_eq!(find(&end, "f").bounds, at(52., 54., 104., 54.));
        assert_eq!(end.surfaces[0].surface.bounds, at(52., 54., 104., 54.));
        assert!(find(&end, "f").level > find(&end, "a").level);

        // Docked again, it stays in front until it is there.
        motion.settle();
        let two = split("all", Direction::Horizontal, 0.5, block("a"), block("f"));
        motion.go_to(target(two, None), true);
        let middle = motion.frames_at(0.5);
        assert!(find(&middle, "f").level > find(&middle, "a").level);
        assert!(middle.surfaces[0].is_leaving);
        motion.settle();
        assert!(motion.surfaces.is_empty());
    }

    #[test]
    fn a_minimized_layer_goes_to_its_capsule_with_its_content_as_large_as_before() {
        let mut motion = PaneMotion::new(all(&floating("l", false)));
        motion.go_to(all(&floating("l", true)), true);
        assert_eq!(motion.plan.as_ref().unwrap().motion, Motion::PaneMinimize);
        let early = find(&motion.frames_at(0.25), "f");
        assert_eq!(early.content, size(px(104.), px(54.)));
        assert_eq!(early.opacity, 0.5);
        let end = motion.frames_at(1.);
        assert!(
            end.panes
                .iter()
                .all(|frame| frame.block != BlockId::new("f"))
        );
        let capsule = metrics().capsule;
        assert_eq!(end.surfaces[0].surface.bounds.size, capsule);
        assert_eq!(end.surfaces[0].surface.radius, capsule.height / 2.);
        assert_eq!(end.surfaces[0].surface.capsule, 1.);
        motion.settle();
        assert!(motion.has(&BlockId::new("f")), "it is still open");
    }

    #[test]
    fn a_zoomed_floating_pane_is_in_front_of_everything() {
        let mut layers = floating("l", false);
        let mut other = layers.floats[0].clone();
        other.id = LayerId::new("m");
        other.layout = block("g");
        layers.floats.push(other);
        let mut motion = PaneMotion::new(all(&layers));
        let zoomed = Target {
            front: Some(BlockId::new("f")),
            ..all(&layers)
        };
        motion.go_to(zoomed, true);
        let end = motion.frames_at(1.);
        assert_eq!(find(&end, "f").bounds, at(0., 0., 208., 108.));
        assert!(find(&end, "f").level > find(&end, "g").level);
        let surface = |id: &str| {
            let mut surfaces = end.surfaces.iter();
            let found = surfaces.find(|frame| frame.layer == LayerId::new(id));
            found.unwrap().clone()
        };
        assert_eq!(surface("l").surface.bounds, at(0., 0., 208., 108.));
        assert!(surface("l").level > find(&end, "g").level);
        assert!(surface("l").level <= find(&end, "f").level);
    }

    #[test]
    fn a_layer_that_gets_its_real_id_does_not_move() {
        let mut motion = PaneMotion::new(target(block("a"), None));
        motion.go_to(all(&floating("pending", false)), true);
        let before = motion.frames_at(0.5).surfaces;
        motion.go_to(all(&floating("real", false)), true);
        let after = motion.frames_at(0.5).surfaces;
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].layer, LayerId::new("real"));
        assert_eq!(after[0].surface, before[0].surface);
    }
}
