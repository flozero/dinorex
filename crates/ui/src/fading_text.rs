//! One line of text that fades out where it does not fit, instead of ending in "…".

use gpui::{
    App, AvailableSpace, Bounds, Edges, Element, ElementId, GlobalElementId, Hsla,
    InspectorElementId, LayoutId, Pixels, ShapedLine, SharedString, Style, TextAlign, TextRun,
    Window, point, px, size,
};

const FADE: Pixels = px(20.);

/// The fade on both sides of a text that scrolls.
const SCROLLED_FADE: Pixels = px(8.);

/// The text takes the style of its parent, and at most its width.
pub fn fading_text(text: impl Into<SharedString>) -> FadingText {
    FadingText {
        text: text.into(),
        end: None,
        scrolled: None,
    }
}

pub struct FadingText {
    text: SharedString,
    end: Option<(SharedString, Hsla)>,
    scrolled: Option<Pixels>,
}

impl FadingText {
    /// More text on the same line, in another color.
    pub fn then(mut self, text: impl Into<SharedString>, color: Hsla) -> Self {
        self.end = Some((text.into(), color));
        self
    }

    /// Moves the text to the left.
    pub fn scrolled(mut self, offset: Pixels) -> Self {
        self.scrolled = Some(offset);
        self
    }

    fn shape(&self, window: &mut Window) -> ShapedLine {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let start = style.to_run(self.text.len());
        let (text, runs) = match &self.end {
            None => (self.text.clone(), vec![start]),
            Some((end, color)) => {
                let end_run = TextRun {
                    len: end.len(),
                    color: *color,
                    ..start.clone()
                };
                (format!("{}{end}", self.text).into(), vec![start, end_run])
            }
        };
        window
            .text_system()
            .shape_line(text, font_size, &runs, None)
    }

    fn fade(&self, text: Pixels, available: Pixels) -> Edges<Pixels> {
        let Some(offset) = self.scrolled else {
            return Edges {
                right: fade_width(text, available),
                ..Default::default()
            };
        };
        let hidden = (text - offset - available).max(px(0.));
        Edges {
            left: SCROLLED_FADE.min(offset),
            right: SCROLLED_FADE.min(hidden),
            ..Default::default()
        }
    }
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
        let line = self.shape(window);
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
        let fade = self.fade(line.width(), bounds.size.width);
        let origin = bounds.origin - point(self.scrolled.unwrap_or_default(), px(0.));
        window.with_fading_edges(bounds, fade, |window| {
            let height = window.line_height();
            let painted = line.paint(origin, height, TextAlign::Left, None, window, cx);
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

    #[test]
    fn scrolled_text_fades_on_the_sides_that_hide_some() {
        let fade = |offset| {
            fading_text("")
                .scrolled(px(offset))
                .fade(px(150.), px(100.))
        };
        assert_eq!((fade(0.).left, fade(0.).right), (px(0.), px(8.)));
        assert_eq!((fade(20.).left, fade(20.).right), (px(8.), px(8.)));
        assert_eq!((fade(50.).left, fade(50.).right), (px(8.), px(0.)));
    }
}
