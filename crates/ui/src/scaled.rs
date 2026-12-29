//! Scales and fades a whole element around a point, for animations.

use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Window, point,
};

/// Draws `child` scaled and faded. Its layout and mouse areas do not move, so
/// keep this for animations.
pub fn scaled(child: impl IntoElement, scale: f32, opacity: f32) -> Scaled {
    Scaled {
        child: child.into_any_element(),
        scale,
        opacity,
        anchor: point(0.5, 0.5),
    }
}

pub struct Scaled {
    child: AnyElement,
    scale: f32,
    opacity: f32,
    anchor: Point<f32>,
}

impl Scaled {
    /// The point that stays in place, from (0, 0) at the top left to (1, 1) at
    /// the bottom right. The center by default.
    pub fn around(mut self, x: f32, y: f32) -> Self {
        self.anchor = point(x, y);
        self
    }

    fn draw<R>(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        f: impl FnOnce(&mut AnyElement, &mut Window) -> R,
    ) -> R {
        let center = bounds.origin
            + point(
                bounds.size.width * self.anchor.x,
                bounds.size.height * self.anchor.y,
            );
        let child = &mut self.child;
        window.with_element_opacity(Some(self.opacity), |window| {
            window.with_scale(center, self.scale, |window| f(child, window))
        })
    }
}

impl Element for Scaled {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.draw(bounds, window, |child, window| {
            child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.draw(bounds, window, |child, window| child.paint(window, cx));
    }
}
