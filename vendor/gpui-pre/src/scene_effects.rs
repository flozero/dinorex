//! HERDR: rounded clips, fading edges and element scaling, applied to primitives as they enter the scene.

use crate::{
    Bounds, ContentMask, Corners, Edges, PaintedPath, Pixels, Point, Primitive, ScaledPixels,
    TransformationMatrix,
};

/// Refers to a [`RoundedClip`] of the scene: 0 is no clip, `n` is the clip at `n - 1`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct RoundedClipId(pub(crate) u32);

impl RoundedClipId {
    /// Not clipped to rounded corners.
    pub const NONE: Self = Self(0);

    pub(crate) fn index(self) -> Option<usize> {
        self.0.checked_sub(1).map(|index| index as usize)
    }
}

/// A rectangle that hides what is painted outside its rounded corners, and
/// fades it out towards its edges.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RoundedClip {
    /// The rectangle, in device pixels.
    pub bounds: Bounds<ScaledPixels>,
    /// Its corner radii.
    pub corner_radii: Corners<ScaledPixels>,
    /// How far from each edge the content starts to fade, 0 for a sharp edge.
    pub fade: Edges<ScaledPixels>,
    /// The clip around this one.
    pub parent: RoundedClipId,
    /// Aligns to 8 bytes.
    pub pad: u32,
}

impl RoundedClip {
    /// Whether `area` reaches a corner or a fading edge. The sharp straight
    /// edges are the content mask's job.
    pub(crate) fn cuts(&self, area: Bounds<ScaledPixels>) -> bool {
        let radii = &self.corner_radii;
        let left = area.left() - self.bounds.left();
        let top = area.top() - self.bounds.top();
        let right = self.bounds.right() - area.right();
        let bottom = self.bounds.bottom() - area.bottom();
        let reaches = |x: ScaledPixels, y: ScaledPixels, radius: ScaledPixels| {
            x.0 < radius.0 && y.0 < radius.0
        };
        let fade = &self.fade;
        left.0 < fade.left.0
            || top.0 < fade.top.0
            || right.0 < fade.right.0
            || bottom.0 < fade.bottom.0
            || reaches(left, top, radii.top_left)
            || reaches(right, top, radii.top_right)
            || reaches(right, bottom, radii.bottom_right)
            || reaches(left, bottom, radii.bottom_left)
    }
}

/// A uniform scale followed by a translation, in device pixels.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct SceneTransform {
    pub scale: f32,
    pub offset: Point<ScaledPixels>,
}

impl Default for SceneTransform {
    fn default() -> Self {
        Self {
            scale: 1.,
            offset: Point::default(),
        }
    }
}

impl SceneTransform {
    /// Scales around a point that stays in place.
    pub fn around(center: Point<ScaledPixels>, scale: f32) -> Self {
        let still = |value: ScaledPixels| ScaledPixels(value.0 * (1. - scale));
        Self {
            scale,
            offset: center.map(still),
        }
    }

    pub fn is_unit(&self) -> bool {
        *self == Self::default()
    }

    /// The transform that applies `inner` first, then `self`.
    pub fn compose(&self, inner: Self) -> Self {
        Self {
            scale: self.scale * inner.scale,
            offset: self.point(inner.offset),
        }
    }

    pub fn length(&self, value: ScaledPixels) -> ScaledPixels {
        ScaledPixels(value.0 * self.scale)
    }

    pub fn point(&self, at: Point<ScaledPixels>) -> Point<ScaledPixels> {
        at.map(|value| self.length(value)) + self.offset
    }

    pub fn bounds(&self, bounds: Bounds<ScaledPixels>) -> Bounds<ScaledPixels> {
        Bounds {
            origin: self.point(bounds.origin),
            size: bounds.size.map(|value| self.length(value)),
        }
    }

    pub fn corners(&self, corners: Corners<ScaledPixels>) -> Corners<ScaledPixels> {
        corners.map(|radius| self.length(*radius))
    }

    pub fn edges(&self, edges: Edges<ScaledPixels>) -> Edges<ScaledPixels> {
        edges.map(|width| self.length(*width))
    }

    pub fn matrix(&self) -> TransformationMatrix {
        TransformationMatrix {
            rotation_scale: [[self.scale, 0.], [0., self.scale]],
            translation: [self.offset.x.0, self.offset.y.0],
        }
    }

    /// The bounds in logical pixels that this transform maps onto `bounds`.
    pub fn unapply(&self, bounds: Bounds<Pixels>, scale_factor: f32) -> Bounds<Pixels> {
        let offset = self.offset.map(|value| Pixels(value.0 / scale_factor));
        Bounds {
            origin: (bounds.origin - offset).map(|value| value / self.scale),
            size: bounds.size.map(|value| value / self.scale),
        }
    }

    fn mask(&self, mask: ContentMask<ScaledPixels>) -> ContentMask<ScaledPixels> {
        ContentMask {
            bounds: self.bounds(mask.bounds),
        }
    }

    pub fn primitive(&self, primitive: Primitive) -> Primitive {
        if self.is_unit() {
            return primitive;
        }
        match primitive {
            Primitive::Shadow(mut shadow) => {
                shadow.bounds = self.bounds(shadow.bounds);
                shadow.corner_radii = self.corners(shadow.corner_radii);
                shadow.element_bounds = self.bounds(shadow.element_bounds);
                shadow.shape_bounds = self.bounds(shadow.shape_bounds);
                shadow.shape_corner_radii = self.corners(shadow.shape_corner_radii);
                shadow.blur_radius = self.length(shadow.blur_radius);
                shadow.content_mask = self.mask(shadow.content_mask);
                Primitive::Shadow(shadow)
            }
            Primitive::Quad(mut quad) => {
                quad.bounds = self.bounds(quad.bounds);
                quad.corner_radii = self.corners(quad.corner_radii);
                quad.border_widths = self.edges(quad.border_widths);
                quad.content_mask = self.mask(quad.content_mask);
                Primitive::Quad(quad)
            }
            Primitive::Underline(mut underline) => {
                underline.bounds = self.bounds(underline.bounds);
                underline.thickness = self.length(underline.thickness);
                underline.content_mask = self.mask(underline.content_mask);
                Primitive::Underline(underline)
            }
            Primitive::MonochromeSprite(mut sprite) => {
                sprite.transformation = self.matrix().compose(sprite.transformation);
                sprite.content_mask = self.mask(sprite.content_mask);
                Primitive::MonochromeSprite(sprite)
            }
            Primitive::SubpixelSprite(mut sprite) => {
                sprite.transformation = self.matrix().compose(sprite.transformation);
                sprite.content_mask = self.mask(sprite.content_mask);
                Primitive::SubpixelSprite(sprite)
            }
            Primitive::PolychromeSprite(mut sprite) => {
                sprite.bounds = self.bounds(sprite.bounds);
                sprite.corner_radii = self.corners(sprite.corner_radii);
                sprite.content_mask = self.mask(sprite.content_mask);
                Primitive::PolychromeSprite(sprite)
            }
            // `PaintedPath::new` has scaled its curves already.
            Primitive::Path(path) => Primitive::Path(path),
            // Not drawn on Linux.
            other @ (Primitive::Surface(_) | Primitive::NativeView(_)) => other,
        }
    }
}

impl Primitive {
    pub(crate) fn rounded_clip(&self) -> RoundedClipId {
        match self {
            Primitive::Shadow(shadow) => shadow.clip,
            Primitive::Quad(quad) => quad.clip,
            Primitive::Path(path) => path.clip(),
            Primitive::Underline(underline) => underline.clip,
            Primitive::MonochromeSprite(sprite) => sprite.clip,
            Primitive::SubpixelSprite(sprite) => sprite.clip,
            Primitive::PolychromeSprite(sprite) => sprite.clip,
            Primitive::Surface(_) | Primitive::NativeView(_) => RoundedClipId::NONE,
        }
    }

    pub(crate) fn set_rounded_clip(&mut self, clip: RoundedClipId) {
        match self {
            Primitive::Shadow(shadow) => shadow.clip = clip,
            Primitive::Quad(quad) => quad.clip = clip,
            Primitive::Path(path) => PaintedPath::set_clip(path, clip),
            Primitive::Underline(underline) => underline.clip = clip,
            Primitive::MonochromeSprite(sprite) => sprite.clip = clip,
            Primitive::SubpixelSprite(sprite) => sprite.clip = clip,
            Primitive::PolychromeSprite(sprite) => sprite.clip = clip,
            Primitive::Surface(_) | Primitive::NativeView(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Quad, Scene, point, size};

    fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
        Bounds {
            origin: point(ScaledPixels(x), ScaledPixels(y)),
            size: size(ScaledPixels(width), ScaledPixels(height)),
        }
    }

    fn quad(bounds: Bounds<ScaledPixels>) -> Quad {
        Quad {
            bounds,
            content_mask: ContentMask { bounds },
            ..Default::default()
        }
    }

    fn rounded(bounds: Bounds<ScaledPixels>) -> RoundedClip {
        RoundedClip {
            bounds,
            corner_radii: Corners::all(ScaledPixels(10.)),
            ..Default::default()
        }
    }

    #[test]
    fn a_fading_edge_cuts_only_what_is_near_it() {
        let clip = RoundedClip {
            bounds: area(0., 0., 100., 20.),
            fade: Edges {
                right: ScaledPixels(20.),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(!clip.cuts(area(0., 0., 80., 20.)));
        assert!(clip.cuts(area(75., 0., 10., 20.)));
    }

    #[test]
    fn only_what_reaches_a_corner_is_clipped() {
        let mut scene = Scene::default();
        let outside = scene.enter_rounded_clip(rounded(area(0., 0., 100., 100.)));
        scene.insert_primitive(quad(area(0., 0., 5., 5.)));
        scene.insert_primitive(quad(area(20., 0., 60., 100.)));
        scene.insert_primitive(quad(area(95., 95., 5., 5.)));
        scene.leave_rounded_clip(outside);
        scene.insert_primitive(quad(area(0., 0., 5., 5.)));
        let clips: Vec<u32> = scene.quads.iter().map(|quad| quad.clip.0).collect();
        assert_eq!(clips, [1, 0, 1, 0]);
    }

    #[test]
    fn a_nested_clip_keeps_the_outer_one() {
        let mut scene = Scene::default();
        let outside = scene.enter_rounded_clip(rounded(area(0., 0., 100., 100.)));
        let outer = scene.enter_rounded_clip(rounded(area(0., 0., 50., 50.)));
        scene.insert_primitive(quad(area(0., 0., 5., 5.)));
        scene.leave_rounded_clip(outer);
        scene.leave_rounded_clip(outside);
        assert_eq!(scene.quads[0].clip, RoundedClipId(2));
        assert_eq!(scene.rounded_clips()[1].parent, RoundedClipId(1));
    }

    #[test]
    fn a_replayed_primitive_finds_its_clip_in_the_new_scene() {
        let mut previous = Scene::default();
        let bounds = area(0., 0., 100., 100.);
        previous.enter_rounded_clip(rounded(bounds));
        previous.insert_primitive(quad(area(0., 0., 5., 5.)));

        let mut scene = Scene::default();
        let outside = scene.enter_rounded_clip(rounded(area(200., 0., 100., 100.)));
        scene.leave_rounded_clip(outside);
        scene.replay(0..previous.len(), &previous);
        let clip = scene.quads[0].clip.index().unwrap();
        assert_eq!(scene.rounded_clips()[clip].bounds, bounds);
    }

    #[test]
    fn scaling_keeps_the_center_in_place() {
        let center = point(ScaledPixels(50.), ScaledPixels(50.));
        let half = SceneTransform::around(center, 0.5);
        assert_eq!(half.point(center), center);
        assert_eq!(
            half.bounds(area(0., 0., 100., 100.)),
            area(25., 25., 50., 50.)
        );
        let quarter = half.compose(half);
        assert_eq!(
            quarter.bounds(area(0., 0., 100., 100.)),
            area(37.5, 37.5, 25., 25.)
        );
    }

    #[test]
    fn unapply_is_the_inverse_in_logical_pixels() {
        let transform =
            SceneTransform::around(point(ScaledPixels(80.), ScaledPixels(40.)), 0.5);
        let logical = Bounds {
            origin: point(Pixels(10.), Pixels(20.)),
            size: size(Pixels(30.), Pixels(40.)),
        };
        let layout = transform.unapply(logical, 2.);
        assert_eq!(transform.bounds(layout.scale(2.)), logical.scale(2.));
    }
}
