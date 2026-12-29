//! Notices and callouts, to compare with the references.
//!
//! `cards light|dark [error|warning|busy|undo|done]…` shows these notices one after the other.

use dinorex_ui::*;
use gpui::{
    App, Bounds, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};
use std::time::Duration;

struct Cards {
    notices: Entity<NoticeArea>,
    targets: [Target; 3],
}

fn notice(name: &str) -> Notice {
    match name {
        "error" => Notice::new(NoticeKind::Error, "Action failed").detail(
            "The tab cannot be shown. The server has closed it a moment ago, with every pane in it",
        ),
        "warning" => Notice::new(NoticeKind::Warning, "2 problems in a file")
            .detail("line 15: this must be a text, not a table")
            .button("Open File", |_, _| ()),
        "busy" => {
            Notice::new(NoticeKind::Busy(Some(40)), "Sending 3 files…").button("Cancel", |_, _| ())
        }
        "undo" => Notice::new(NoticeKind::Info, "Tab closed").button("Undo", |_, _| ()),
        _ => Notice::new(NoticeKind::Done, "Everything is up to date"),
    }
}

fn card(cx: &App) -> impl IntoElement + use<> {
    let button = |label, kind| pill_button(label, label, kind, cx).flex_1();
    let title = div()
        .flex()
        .justify_center()
        .text_role(TextRole::CardTitle)
        .child("Close this one?");
    let buttons = div()
        .flex()
        .gap(px(6.))
        .child(button("Cancel", PillKind::Quiet))
        .child(button("Close Tab", PillKind::Danger));
    div()
        .p(px(10.))
        .w(px(222.))
        .flex()
        .flex_col()
        .gap(px(9.))
        .child(title)
        .child(buttons)
}

impl Render for Cards {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let square = |target: &Target| {
            div()
                .absolute()
                .size(px(22.))
                .bg(theme.surfaces.tab_selected)
                .child(target.mark())
        };
        let [first, second, third] = &self.targets;
        let cards = self.targets.each_ref().map(|to| callout(card(cx), to, 1.));
        div()
            .relative()
            .size_full()
            .bg(theme.surfaces.pane)
            .text_color(theme.surfaces.text)
            .child(square(first).left(px(200.)).top(px(20.)))
            .child(square(second).right(px(12.)).top(px(20.)))
            .child(square(third).left(px(100.)).bottom(px(12.)))
            .children(cards)
            .child(div().absolute().inset_0().child(self.notices.clone()))
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let color_scheme = match args.next().as_deref() {
        Some("light") => ColorScheme::Light,
        _ => ColorScheme::Dark,
    };
    let names: Vec<_> = args.collect();
    let app = gpui_platform::application().with_assets(Assets);
    app.run(move |cx| {
        let settings = Settings {
            color_scheme,
            ..Default::default()
        };
        init(settings, cx);
        let bounds = Bounds::centered(None, size(px(780.), px(400.)), cx);
        let options = WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("dinorex-cards".into()),
            ..Default::default()
        };
        let notices = cx.new(|_| NoticeArea::new(Some("Ctrl+Shift+.".into())));
        let area = notices.clone();
        cx.spawn(async move |cx| {
            for name in names {
                area.update(cx, |area, cx| area.show(notice(&name), cx));
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        })
        .detach();
        let targets = Default::default();
        cx.open_window(options, |_, cx| cx.new(|_| Cards { notices, targets }))
            .expect("the window opens");
    });
}
