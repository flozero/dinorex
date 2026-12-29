//! Every control of the settings, on a page like the one they are for.
//!
//! `controls light|dark [sheet]`. The cards of the settings come from the real list: what you
//! change there changes this window. Nothing is written.

use dinorex_ui::controls::*;
use dinorex_ui::settings::list::{Control, Page, Range, Setting, sections};
use dinorex_ui::*;
use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, IntoElement, ParentElement, Render,
    Styled, Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use gpui_base::Root;
use gpui_base::input::InputState;
use std::collections::HashMap;

const PAGES: [(Page, Glyph, u32); 5] = [
    (Page::General, Glyph::Gear, 0x8a8f98),
    (Page::Interface, Glyph::Layers, 0x33363b),
    (Page::Themes, Glyph::Image, 0x7a55d8),
    (Page::Terminal, Glyph::Terminal, 0x2f6b3a),
    (Page::Notifications, Glyph::Message, 0xd0503a),
];

struct Controls {
    page: Page,
    search: Entity<InputState>,
    text: Entity<InputState>,
    color: Entity<ColorField>,
    numbers: HashMap<&'static str, Entity<NumberField>>,
    sheet: FocusHandle,
    has_sheet: bool,
}

impl Controls {
    fn new(has_sheet: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search Settings"));
        let text = cx.new(|cx| InputState::new(window, cx).placeholder("Name of this computer"));
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Settings>(|_, cx| cx.notify()).detach();
        let sheet = cx.focus_handle();
        if has_sheet {
            sheet.focus(window, cx);
        }
        Self {
            page: Page::Interface,
            search,
            text,
            color: cx.new(|cx| ColorField::new(0x3b71a3, window, cx)),
            numbers: HashMap::new(),
            sheet,
            has_sheet,
        }
    }

    fn number(
        &mut self,
        setting: &'static Setting,
        range: Range,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let value = setting.value(Settings::get(cx)).and_then(|it| it.as_f64());
        let value = value.unwrap_or_default();
        let field = self.numbers.entry(setting.name).or_insert_with(|| {
            let field = cx.new(|cx| NumberField::new(value, range, window, cx));
            cx.subscribe(&field, |_, _, NumberChanged(value), cx| {
                change(setting, (*value).into(), cx);
            })
            .detach();
            field
        });
        field.update(cx, |field, cx| field.set_value(value, window, cx));
        field.clone().into_any_element()
    }

    fn control(
        &mut self,
        setting: &'static Setting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let value = setting.value(Settings::get(cx)).unwrap_or_default();
        match setting.control {
            Control::Switch => switch(setting.name, value == true)
                .name(setting.title)
                .on_change(|on, _, cx| change(setting, on.into(), cx))
                .into_any_element(),
            Control::Choices(choices) | Control::Colors(choices) => {
                let selected = choices.iter().position(|choice| value == choice.name);
                let labels = choices.iter().map(|choice| choice.label);
                let choose = |index: usize, _: &mut _, cx: &mut App| {
                    change(setting, choices[index].name.into(), cx)
                };
                match selected {
                    Some(selected) if choices.len() == 2 => {
                        segmented(setting.name, labels, selected)
                            .on_change(choose)
                            .into_any_element()
                    }
                    _ => menu_button(setting.name, labels, selected)
                        .on_change(choose)
                        .into_any_element(),
                }
            }
            Control::Share => slider(
                setting.name,
                value.as_f64().unwrap_or_default() as f32,
                0. ..=1.,
                0.01,
            )
            .name(setting.title)
            .on_change(|value, _, cx| change(setting, f64::from(value).into(), cx))
            .into_any_element(),
            Control::Number(range) => self.number(setting, range, window, cx),
            Control::Theme { dark } => {
                let names: Vec<_> = Themes::get(cx)
                    .iter()
                    .filter(|theme| theme.is_dark() == dark)
                    .map(|theme| theme.name.clone())
                    .collect();
                let selected = names.iter().position(|name| value == name.as_ref());
                let tried = names.clone();
                menu_button(setting.name, names.clone(), selected)
                    .on_change(move |index, _, cx| {
                        change(setting, names[index].as_ref().into(), cx)
                    })
                    .on_try(move |index, _, cx| match index {
                        Some(index) => preview_theme(&tried[index], cx),
                        None => cancel_preview(cx),
                    })
                    .into_any_element()
            }
            Control::Text | Control::Font => div().child("(a text)").into_any_element(),
        }
    }

    fn side(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let search = search_box(&self.search, px(195.), window, cx);
        let rows = PAGES.map(|(page, icon, color)| {
            nav_row(page.title(), icon, color, page.title())
                .selected(page == self.page)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page = page;
                    cx.notify();
                }))
        });
        div()
            .flex_none()
            .w(px(215.))
            .h_full()
            .p(px(10.))
            .bg(Theme::get(cx).surfaces.page_side)
            .child(search)
            .child(div().mt(px(16.)).children(rows))
    }

    /// The controls that no setting shows.
    fn others(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let text = text_box(&self.text, px(220.), window, cx);
        let open = cx.listener(|this, _, window, cx| {
            this.has_sheet = true;
            this.sheet.focus(window, cx);
            cx.notify();
        });
        let buttons = div()
            .flex()
            .gap(px(8.))
            .child(button("quiet", "Open a Sheet", PillKind::Quiet).on_click(open))
            .child(button("main", "Add", PillKind::Main))
            .child(button("danger", "Remove", PillKind::Danger))
            .child(button("off", "Not Now", PillKind::Quiet).disabled(true));
        let off = switch("off", true).disabled(true);
        let card = card()
            .child(setting_row("Label").control(text))
            .child(setting_row("Color").control(self.color.clone()))
            .child(setting_row("Buttons").control(buttons))
            .child(setting_row("A switch that cannot be used").control(off));
        card_section("Other controls", card)
    }

    fn sheet(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| {
                this.has_sheet = false;
                cx.notify();
            });
        };
        let body = card()
            .child(setting_row("Color").control(self.color.clone()))
            .child(setting_row("Close at once").control(switch("once", true)));
        sheet("Add a Host", &self.sheet)
            .on_cancel(close.clone())
            .main("Add", close)
            .child(body)
    }
}

fn change(setting: &Setting, value: serde_json::Value, cx: &mut App) {
    if let Err(problem) = change_setting(setting.name, value, cx) {
        eprintln!("{problem}");
    }
}

impl Render for Controls {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let search = self.search.read(cx).value();
        let page = self.page;
        let mut cards = Vec::new();
        for section in sections() {
            let is_shown = |setting: &&Setting| match search.is_empty() {
                true => section.page == page,
                false => setting.matches(&search),
            };
            let settings = section.settings.iter().filter(|setting| setting.is_ready());
            let rows: Vec<_> = settings
                .filter(is_shown)
                .map(|setting| {
                    setting_row(setting.title)
                        .about(setting.description)
                        .control(self.control(setting, window, cx))
                })
                .collect();
            if !rows.is_empty() {
                cards.push(card_section(section.title, card().children(rows)));
            }
        }
        let side = self.side(window, cx);
        let others = self.others(window, cx);
        let sheet = self.has_sheet.then(|| self.sheet(cx));
        let surfaces = &Theme::get(cx).surfaces;
        let content = div()
            .id("content")
            .flex_1()
            .h_full()
            .p(px(20.))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(24.))
                    .w(px(484.))
                    .child(div().text_role(TextRole::Title).child(page.title()))
                    .child(others)
                    .children(cards),
            );
        div()
            .relative()
            .flex()
            .size_full()
            .bg(surfaces.page)
            .text_color(surfaces.text)
            .text_role(TextRole::Row)
            .child(side)
            .child(content)
            .children(sheet)
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let has = |name: &str| arguments.iter().any(|argument| argument == name);
    let color_scheme = match has("light") {
        true => ColorScheme::Light,
        false => ColorScheme::Dark,
    };
    let has_sheet = has("sheet");
    let app = gpui_platform::application().with_assets(Assets);
    app.run(move |cx| {
        let settings = Settings {
            color_scheme,
            ..Default::default()
        };
        init(settings, cx);
        let bounds = Bounds::centered(None, size(px(740.), px(620.)), cx);
        let options = WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("dinorex-controls".into()),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            let controls = cx.new(|cx| Controls::new(has_sheet, window, cx));
            cx.new(|cx| Root::new(controls, window, cx))
        })
        .expect("window");
    });
}
