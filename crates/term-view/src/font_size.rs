//! The size of the text: the one of the settings, changed for every pane and then for this one.

use dinorex_ui::Settings;
use gpui::{App, Context, Global, Pixels, px};

use crate::view::TerminalView;

/// Points added in every pane.
#[derive(Default)]
struct AllPanes(f32);

impl Global for AllPanes {}

pub fn init(cx: &mut App) {
    cx.set_global(AllPanes::default());
}

fn size(points: f32, cx: &App) -> Pixels {
    let size = Settings::get(cx).terminal_font_size + px(points);
    size.clamp(px(1.0), px(255.0))
}

/// Changes the size in every pane, in points.
pub fn change_all(points: f32, cx: &mut App) {
    let before = cx.global::<AllPanes>().0;
    let after = before + points;
    // At the end of the range more steps would have to be undone first.
    if size(after, cx) != size(before, cx) {
        cx.set_global(AllPanes(after));
    }
}

pub fn reset_all(cx: &mut App) {
    cx.set_global(AllPanes::default());
}

impl TerminalView {
    pub(crate) fn font_size(&self, cx: &App) -> Pixels {
        size(cx.global::<AllPanes>().0 + self.font_change, cx)
    }

    /// Changes the size of the text of this pane, in points.
    pub(crate) fn change_font_size(&mut self, points: f32, cx: &mut Context<Self>) {
        let before = self.font_size(cx);
        self.font_change += points;
        if self.font_size(cx) == before {
            self.font_change -= points;
        }
        cx.notify();
    }

    pub(crate) fn reset_font_size(&mut self, cx: &mut Context<Self>) {
        self.font_change = 0.0;
        cx.notify();
    }

    /// Draws again when the size of every pane changes.
    pub(crate) fn follow_font_size(cx: &mut Context<Self>) -> gpui::Subscription {
        cx.observe_global::<AllPanes>(|_, cx| cx.notify())
    }
}
