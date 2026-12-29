//! One line of text that fades out where it does not fit, instead of ending in "…".

use gpui::{
    App, AvailableSpace, Bounds, Edges, Element, ElementId, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, ShapedLine, SharedString, Style, TextAlign, Window, px, size,
};

const FADE: Pixels = px(20.);

/// The text takes the style of its parent, and at most its width.
pub fn fading_text(text: impl Into<SharedString>) -> FadingText {
    FadingText { text: text.into() }
}

pub struct FadingText {
    text: SharedString,
}

/// How much of the right side fades: nothing when the text fits.
fn fade_width(text: Pixels, available: Pixels) -> Pixels {
    if text <= available {
        px(0.)
    } else {
        FADE.min(available)
    }
}

impl Element for FadingText {
    type RequestLayoutState = ShapedLine;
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
        _: &mut App,
    ) -> (LayoutId, ShapedLine) {
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let runs = [text_style.to_run(self.text.len())];
        let line = window
            .text_system()
            .shape_line(self.text.clone(), font_size, &runs, None);

        let mut style = Style::default();
        style.min_size.width = px(0.).into();
        let text_width = line.width().ceil();
        let line_height = window.line_height();
        let layout = window.request_measured_layout(style, move |known, available, _, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(width) => text_width.min(width),
                AvailableSpace::MinContent => px(0.),
                AvailableSpace::MaxContent => text_width,
            });
            size(width, line_height)
        });
        (layout, line)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut ShapedLine,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        line: &mut ShapedLine,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let fade = Edges {
            right: fade_width(line.width(), bounds.size.width),
            ..Default::default()
        };
        window.with_fading_edges(bounds, fade, |window| {
            let height = window.line_height();
            let painted = line.paint(bounds.origin, height, TextAlign::Left, None, window, cx);
            if let Err(error) = painted {
                eprintln!("text not drawn: {error}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_that_does_not_fit_fades() {
        assert_eq!(fade_width(px(100.), px(100.)), px(0.));
        assert_eq!(fade_width(px(101.), px(100.)), px(20.));
        assert_eq!(fade_width(px(101.), px(8.)), px(8.));
    }
}
