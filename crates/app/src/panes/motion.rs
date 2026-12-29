//! How the panes of a tab go from one layout to the next.
//!
//! The content of a pane has one size for the whole motion, the larger of the two ends, and the
//! frame around it uncovers or covers it. So a terminal changes size once, never on the way.

use super::places::Places;
use dinorex_ui::{AnimationStyle, Motion};
use gpui::{App, Bounds, Pixels, Size, Window, point, px, size};
use gpui_base::motion::{Interpolate, MotionStatus, TransitionState};
use rex_client::{BlockId, Content, Direction, Node, Toward};
use std::collections::HashMap;

/// A pane that opens or closes is never thinner: it fades instead.
const THINNEST: Pixels = px(32.);

/// Where the panes of a tab must be.
#[derive(Clone, Debug)]
pub struct Target {
    pub layout: Node,
    pub area: Size<Pixels>,
    /// The places without zoom.
    pub places: Places,
    /// The same, in the area the content must be ready for.
    pub contents: Places,
    pub content_area: Size<Pixels>,
    pub zoomed: Option<BlockId>,
}

impl Target {
    fn is_like(&self, other: &Self) -> bool {
        self.places.panes == other.places.panes
            && self.contents.panes == other.contents.panes
            && self.zoomed == other.zoomed
            && self.area == other.area
    }

    fn pose(&self, block: &BlockId) -> Option<Pose> {
        let (rect, content) = match self.zoomed.as_ref() == Some(block) {
            true => (
                Bounds::new(point(px(0.), px(0.)), self.area),
                self.content_area,
            ),
            false => (self.places.of(block)?, self.contents.of(block)?.size),
        };
        let shown = self.zoomed.as_ref().is_none_or(|zoomed| zoomed == block);
        Some(Pose {
            rect,
            content,
            opacity: if shown { 1. } else { 0. },
            content_opacity: 1.,
        })
    }

    fn blocks(&self) -> impl Iterator<Item = &BlockId> {
        self.places.panes.iter().map(|(block, _)| block)
    }

    fn rename(&mut self, old: &BlockId, new: &BlockId) {
        let panes = self.places.panes.iter_mut().chain(&mut self.contents.panes);
        for (block, _) in panes {
            if block == old {
                *block = new.clone();
            }
        }
        if self.zoomed.as_ref() == Some(old) {
            self.zoomed = Some(new.clone());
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
    /// The frames are drawn in this order.
    pub level: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Stays,
    /// Opens from this edge, or closes to it.
    Enters(Toward),
    Leaves(Toward),
}

#[derive(Clone, Debug)]
struct Step {
    block: BlockId,
    role: Role,
    from: Pose,
    to: Pose,
    level: u8,
}

struct Plan {
    motion: Motion,
    clock: Option<TransitionState<f32>>,
    steps: Vec<Step>,
}

pub struct PaneMotion {
    target: Target,
    /// The panes on screen in the last frame, with the ones that leave.
    now: HashMap<BlockId, Pose>,
    plan: Option<Plan>,
}

impl PaneMotion {
    pub fn new(target: Target) -> Self {
        let mut motion = Self {
            target,
            now: HashMap::new(),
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
        if target.is_like(&self.target) {
            self.target.layout = target.layout;
            self.target.places.dividers = target.places.dividers;
            return;
        }
        let old = std::mem::replace(&mut self.target, target);
        let (area, content_area) = (self.target.area, self.target.content_area);
        if !animate || (old.area, old.content_area) != (area, content_area) {
            return self.settle();
        }
        let new = &self.target;
        let same_panes = old.places.panes.len() == new.places.panes.len()
            && old.blocks().all(|block| new.places.of(block).is_some());
        let motion = match (same_panes, old.zoomed == new.zoomed) {
            (false, _) => Motion::PaneSplit,
            (true, false) => Motion::PaneZoom,
            (true, true) => Motion::PaneMove,
        };
        let steps = self.steps(&old, motion);
        self.plan = Some(Plan {
            motion,
            clock: None,
            steps,
        });
    }

    fn settle(&mut self) {
        self.plan = None;
        let target = &self.target;
        let pose = |block: &BlockId| Some((block.clone(), target.pose(block)?));
        self.now = target.blocks().filter_map(pose).collect();
    }

    fn steps(&self, old: &Target, motion: Motion) -> Vec<Step> {
        let new = &self.target;
        let mut steps = Vec::new();
        for block in new.blocks() {
            let Some(to) = new.pose(block) else { continue };
            let zooms = |target: &Target| target.zoomed.as_ref() == Some(block);
            let in_front = zooms(new) || (motion == Motion::PaneZoom && zooms(old));
            let (role, from) = match self.now.get(block) {
                Some(now) => (Role::Stays, *now),
                None => match beside(&new.layout, block) {
                    Some((edge, others)) => {
                        let rect = folded(to.rect, edge, edge_of(&others, edge, &old.places));
                        let from = Pose {
                            rect,
                            content_opacity: 0.,
                            ..to
                        };
                        (Role::Enters(edge), from)
                    }
                    None => (Role::Stays, to),
                },
            };
            steps.push(Step {
                block: block.clone(),
                role,
                from,
                to,
                level: if in_front { 2 } else { 1 },
            });
        }
        for (block, now) in &self.now {
            if new.places.of(block).is_some() {
                continue;
            }
            let goes_on = self.plan.as_ref().and_then(|plan| {
                let is_it = |step: &&Step| step.block == *block;
                let step = plan.steps.iter().find(is_it)?;
                matches!(step.role, Role::Leaves(_)).then_some((step.role, step.to))
            });
            let (role, to) = match (goes_on, beside(&old.layout, block)) {
                (Some(going), _) => going,
                (None, Some((edge, others))) => {
                    let to = Pose {
                        rect: folded(now.rect, edge, edge_of(&others, edge, &new.places)),
                        content_opacity: 0.,
                        ..*now
                    };
                    (Role::Leaves(edge), to)
                }
                (None, None) => continue,
            };
            steps.push(Step {
                block: block.clone(),
                role,
                from: *now,
                to,
                level: 0,
            });
        }
        // Panes that leave are not in a set order: a stable one keeps the frames the same.
        steps.sort_by(|a, b| (a.level, &a.block).cmp(&(b.level, &b.block)));
        steps
    }

    /// The panes to draw now. Asks for the next frame while they move.
    pub fn frames(
        &mut self,
        style: AnimationStyle,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<PaneFrame> {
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
        let shown = target.blocks().filter_map(|block| {
            let pose = target.pose(block).filter(|pose| pose.opacity > 0.)?;
            Some(frame(block, Role::Stays, pose, 1))
        });
        shown.collect()
    }

    fn frames_at(&mut self, progress: f32) -> Vec<PaneFrame> {
        let Some(plan) = &self.plan else {
            return Vec::new();
        };
        let mut frames = Vec::new();
        for step in &plan.steps {
            let pose = step.at(progress);
            self.now.insert(step.block.clone(), pose);
            let frame = frame(&step.block, step.role, pose, step.level);
            if frame.opacity > 0. {
                frames.push(frame);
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
            Role::Leaves(_) => from.content,
        };
        Pose {
            rect,
            content,
            opacity: fade(from.opacity, to.opacity, progress),
            content_opacity: from.content_opacity.interpolate(&to.content_opacity, done),
        }
    }
}

fn frame(block: &BlockId, role: Role, pose: Pose, level: u8) -> PaneFrame {
    let mut frame = PaneFrame {
        block: block.clone(),
        bounds: pose.rect,
        content: pose.content,
        header_width: pose.rect.size.width,
        opacity: pose.opacity,
        content_opacity: pose.content_opacity,
        leaving: matches!(role, Role::Leaves(_)),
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

fn smooth(progress: f32) -> f32 {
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
fn edge_of(blocks: &[&BlockId], edge: Toward, places: &Places) -> Option<Pixels> {
    let rects = blocks.iter().filter_map(|block| places.of(block));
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
    use super::super::places::Sizes;
    use super::super::places::tests::{at, block, split, three};
    use super::*;

    fn target(layout: Node, zoomed: Option<&str>) -> Target {
        let area = size(px(208.), px(108.));
        let sizes = Sizes {
            gap: px(8.),
            min: size(px(20.), px(10.)),
        };
        let places = Places::new(&layout, area, sizes);
        Target {
            contents: places.clone(),
            places,
            layout,
            area,
            content_area: area,
            zoomed: zoomed.map(BlockId::new),
        }
    }

    fn find(frames: &[PaneFrame], name: &str) -> PaneFrame {
        let block = BlockId::new(name);
        let found = frames.iter().find(|frame| frame.block == block);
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
        assert_eq!(start.len(), 1, "the new pane is not visible yet");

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
        assert_eq!(early.last().unwrap().block, BlockId::new("b"));
        assert_eq!(motion.frames_at(0.6).len(), 1);

        motion.settle();
        motion.go_to(target(three(), None), true);
        assert_eq!(motion.frames_at(0.4).len(), 1);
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
}
