//! Every kind of picker over an empty window, to compare with the references.
//!
//! `pickers dark commands`. The first word picks the colors: `light`, `dark` or `auto`. The second
//! one picks the list: see `SAMPLES`. What happens is printed.

use dinorex_ui::picker::{Item, Kind, Mode, Page, Picker, PickerEvent, Section};
use dinorex_ui::*;
use gpui::{
    App, Bounds, Context, Entity, Subscription, Window, WindowBounds, WindowOptions, deferred, div,
    prelude::*, px, size,
};
use std::time::Duration;

type Sample = (&'static str, Kind, fn() -> Page);

const SAMPLES: [Sample; 10] = [
    ("commands", Kind::Palette, commands),
    ("projects", Kind::Palette, projects),
    ("themes", Kind::Palette, themes),
    ("several", Kind::Palette, several),
    ("rename", Kind::Palette, rename),
    ("folders", Kind::Palette, folders),
    ("long", Kind::Palette, long),
    ("loading", Kind::Palette, loading),
    ("switcher", Kind::Switcher, switcher),
    ("sessions", Kind::Popup, sessions),
];

fn commands() -> Page {
    let command = |title: &'static str, keys: &'static str| {
        let item = Item::new(title, title);
        if keys.is_empty() {
            item
        } else {
            item.shortcut(keys)
        }
    };
    let general = vec![
        command("Pick a Theme…", "Ctrl+K").opens_page(),
        command("Open Project…", "").opens_page(),
        command("Rename This Tab…", "").opens_page(),
        command("Add Columns…", "").opens_page(),
        command("Go to Folder…", "Ctrl+Shift+G").opens_page(),
        command("New Tab", "Ctrl+Shift+T"),
        command("New Window", "Ctrl+Shift+N"),
        command("Next Tab", "Ctrl+Tab"),
        command("Previous Tab", "Ctrl+Shift+Tab"),
        command("Reopen What Was Closed", "").disabled("Nothing was closed yet."),
        command("Be Quiet", ""),
        command("Remind Me Later", "Alt+Shift+U"),
    ];
    let panes = vec![
        command("Split Right", "Ctrl+Shift+D").keywords("columns"),
        command("Split Down", "Ctrl+Shift+E").keywords("rows"),
        command("Larger Text", "Ctrl++").keywords("zoom font size"),
        command("Smaller Text", "Ctrl+-").keywords("zoom font size"),
        command("Close Pane", "Ctrl+Shift+W"),
        command(
            "A Command with a Name That Is Really Much Too Long",
            "Ctrl+L",
        ),
    ];
    let sections = vec![Section::new(general), Section::titled("Panes", panes)];
    Page::new("commands", "Type a command…", sections)
        .enter("Run")
        .action("bind", "Change Shortcut", "ctrl-enter")
}

fn projects() -> Page {
    let project = |name: &'static str, path: &'static str, icon| {
        Item::new(name, name).subtitle(path).icon(icon)
    };
    let items = vec![
        project("lighthouse.example", "~/www/lighthouse", Icon::Globe),
        project("Harbor", "~/dev/apps/harbor", Icon::Terminal),
        project("Tide Tables", "~/dev/apps/tide-tables", Icon::Server),
    ];
    Page::new("projects", "Which one?", vec![Section::new(items)]).titled("Projects")
}

fn themes() -> Page {
    let names = ["Dune", "Fjord", "Lagoon", "Moss", "Slate", "Terracotta"];
    let item = |name: &&'static str| Item::new(*name, *name).checked(*name == "Moss");
    let items = names.iter().map(item).collect();
    let mut page = Page::new("themes", "Choose colors…", vec![Section::new(items)]).titled("Theme");
    page.starts_on_checked = true;
    page.previews = true;
    page
}

fn several() -> Page {
    let names = ["Name", "Owner", "Size", "Last Change", "Permissions"];
    let item = |name: &&'static str| Item::new(*name, *name).checked(name.len() == 4);
    let items = names.iter().map(item).collect();
    let mode = Mode::Several {
        confirm: "Add".into(),
    };
    Page::new("several", "Choose columns…", vec![Section::new(items)])
        .titled("Columns")
        .mode(mode)
}

fn rename() -> Page {
    let mode = Mode::Text {
        confirm: "Rename to".into(),
    };
    let mut page = Page::new("rename", "New name", Vec::new())
        .titled("Rename Tab")
        .mode(mode);
    page.text = "build logs".into();
    page
}

fn folders() -> Page {
    let folder = |path: &'static str| Item::new(path, path).icon(Icon::Session);
    let items = ["~/dev", "~/dev/harbor", "~/documents", "~/music"];
    let mode = Mode::OneOrText {
        confirm: "Go to".into(),
    };
    let sections = vec![Section::new(items.into_iter().map(folder).collect())];
    let mut page = Page::new("folders", "Folder", sections)
        .titled("Go to")
        .mode(mode);
    page.completes = true;
    page
}

fn long() -> Page {
    let item = |index: usize| {
        let path = format!("~/logs/2026/{index:05}.log");
        Item::new(format!("{index}"), format!("Log number {index}")).subtitle(path)
    };
    let items = (1..=10_000).map(item).collect();
    Page::new("long", "Search 10,000 logs…", vec![Section::new(items)])
}

/// Its items come after two seconds.
fn loading() -> Page {
    let mut page = Page::new("loading", "Search branches…", Vec::new()).titled("Branch");
    page.loading = true;
    page
}

fn switcher() -> Page {
    let program =
        |name: &'static str, glyph, color| Item::new(name, name).program(Tile::new(glyph, color));
    let notes = vec![
        program("Plan of the garden", Glyph::Agent, 0xb0683a).detail("Done 19h"),
        program("List of seeds to order", Glyph::Agent, 0xb0683a).detail("Done 1m"),
    ];
    let harbor = vec![
        program("fish", Glyph::Terminal, 0x3b7a8f),
        program("monitor", Glyph::Graph, 0x7a2f2f).detail("Working"),
        program("boat server", Glyph::Terminal, 0x3b7a8f).checked(true),
    ];
    let sections = vec![
        Section::titled("notes", notes),
        Section::titled("harbor", harbor),
    ];
    let mut page = Page::new("switcher", "Where to…", sections);
    page.starts_on_checked = true;
    page
}

fn sessions() -> Page {
    let session = |name: &'static str| Item::new(name, name);
    let sessions = vec![
        session("harbor").checked(true),
        session("notes"),
        session("deploy"),
    ];
    let new = Item::new("new", "New Session")
        .icon(Icon::SessionPlus)
        .shortcut("Ctrl+Shift+S");
    let sections = vec![Section::new(sessions), Section::after_line(vec![new])];
    let mode = Mode::OneOrText {
        confirm: "Create".into(),
    };
    let mut page = Page::new("sessions", "Find or name a session", sections).mode(mode);
    page.numbered = true;
    page
}

struct Demo {
    picker: Option<Entity<Picker>>,
    kind: Kind,
    clicks: usize,
    _events: Subscription,
}

impl Demo {
    fn new(name: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sample = SAMPLES.iter().find(|sample| sample.0 == name);
        let (_, kind, page) = sample.unwrap_or(&SAMPLES[0]);
        let picker = cx.new(|cx| Picker::new(*kind, page(), window, cx));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            this.update(cx, |this, cx| this.finish_loading(cx)).ok();
        })
        .detach();
        Self {
            _events: cx.subscribe_in(&picker, window, Self::event),
            picker: Some(picker),
            kind: *kind,
            clicks: 0,
        }
    }

    fn finish_loading(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = &self.picker else { return };
        let branch = |name: &'static str| Item::new(name, name);
        let items = ["main", "tides", "fix-anchors"].map(branch).to_vec();
        picker.update(cx, |picker, cx| {
            picker.set_loading("loading", false, cx);
            picker.set_sections("loading", vec![Section::new(items)], cx);
        });
    }

    fn event(
        &mut self,
        picker: &Entity<Picker>,
        event: &PickerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        println!("{event:?}");
        match event {
            PickerEvent::Chosen { page, item } if page == "commands" => {
                let page = match item.as_ref() {
                    "Pick a Theme…" => themes(),
                    "Open Project…" => projects(),
                    "Rename This Tab…" => rename(),
                    "Add Columns…" => several(),
                    "Go to Folder…" => folders(),
                    _ => return self.close(cx),
                };
                picker.update(cx, |picker, cx| picker.open(page, window, cx));
            }
            PickerEvent::Completed { item, .. } => {
                let path = item.clone();
                picker.update(cx, |picker, cx| picker.set_text(path, window, cx));
            }
            PickerEvent::Chosen { .. }
            | PickerEvent::Confirmed { .. }
            | PickerEvent::Entered { .. }
            | PickerEvent::Dismissed { .. } => self.close(cx),
            _ => {}
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.picker = None;
        cx.notify();
    }
}

impl Render for Demo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let surfaces = &Theme::get(cx).surfaces;
        let pane = |id: &'static str| {
            div()
                .id(id)
                .flex_1()
                .rounded(px(10.))
                .border_1()
                .border_color(surfaces.pane_border)
                .bg(surfaces.pane)
        };
        let clicks = format!("{} clicks", self.clicks);
        let left = pane("left")
            .p(px(12.))
            .child(clicks)
            .on_click(cx.listener(|this, _, _, cx| {
                this.clicks += 1;
                cx.notify();
            }));
        let layer = div().absolute().inset_0();
        let layer = layer.when(self.kind == Kind::Popup, |layer| {
            layer.pt(px(40.)).pl(px(40.)).flex().items_start()
        });
        div()
            .relative()
            .flex()
            .size_full()
            .gap(px(8.))
            .p(px(8.))
            .pt(px(46.))
            .bg(surfaces.window)
            .text_color(surfaces.text)
            .text_role(TextRole::Row)
            .child(left)
            .child(pane("right"))
            .children(
                self.picker
                    .clone()
                    .map(|picker| deferred(layer.child(picker))),
            )
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let color_scheme = match args.next().as_deref() {
        Some("light") => ColorScheme::Light,
        Some("dark") => ColorScheme::Dark,
        _ => ColorScheme::Auto,
    };
    let sample = args.next().unwrap_or_default();
    let app = gpui_platform::application().with_assets(Assets);
    app.run(move |cx: &mut App| {
        let settings = Settings {
            color_scheme,
            ..Default::default()
        };
        init(settings, cx);
        let bounds = Bounds::centered(None, size(px(1060.), px(650.)), cx);
        let options = WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some("dinorex-pickers".into()),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| Demo::new(&sample, window, cx))
        })
        .expect("the window of the gallery");
    });
}
