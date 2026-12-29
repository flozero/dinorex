//! The live figures of dinorex, of the graphics card and of what is said to the server.

use crate::core::Core;
use crate::diagnostics::{Counts, EVERY, Figures, Rates, readable_bytes};
use crate::hosts;
use dinorex_ui::controls::{SettingRow, card, card_section, setting_row};
use dinorex_ui::{TextRole, Theme, Typography};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, Hsla, IntoElement, ParentElement, Pixels, Render,
    SharedString, Styled, Task, Window, div, px, relative,
};
use rex_client::{API_REVISION, Exchange, exchanges};
use serde_json::json;
use std::time::{Duration, Instant};

const CHART: Pixels = px(120.);
const CHART_HEIGHT: Pixels = px(18.);
/// The requests in the list.
const SHOWN: usize = 12;
/// Asked again and again, to know how fast the server answers and which process it is. It is not in
/// the list.
const PROBE: &str = "server.status";
/// A server that is well answers before this.
const SILENCE: Duration = Duration::from_secs(2);
const NOT_SAID: &str = "The driver does not say";

pub struct DiagnosticsPage {
    core: Entity<Core>,
    figures: Figures,
    /// The process of the server, when it is on this computer.
    server: Option<u32>,
    probe: Option<Task<()>>,
    /// The first question without an answer.
    silent_since: Option<Instant>,
    /// It was on screen since the last reading.
    is_seen: bool,
    reading: Option<Task<()>>,
}

impl DiagnosticsPage {
    pub fn new(core: Entity<Core>) -> Self {
        Self {
            core,
            figures: Figures::default(),
            server: None,
            probe: None,
            silent_since: None,
            is_seen: false,
            reading: None,
        }
    }

    /// Reads the figures again and again, until nobody looks at the page any more.
    fn start(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.figures = Figures::default();
        (self.probe, self.silent_since) = (None, None);
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            // It stops when the window closes too.
            while let Ok(Some(counts)) = this.update_in(cx, Self::read) {
                let counts = counts.await;
                let shown = this.update(cx, |this, cx| {
                    this.figures.add(counts);
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
                cx.background_executor().timer(EVERY).await;
            }
        }));
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Task<Counts>> {
        if !std::mem::take(&mut self.is_seen) {
            self.reading = None;
            return None;
        }
        if self.probe.is_none() {
            self.ask_server(cx);
        }
        // They do not wait for the server: it can be stuck.
        let (frames, server) = (window.frames(), self.server);
        Some(cx.background_spawn(async move { Counts::read(frames, server) }))
    }

    /// How long the answer took is in the list of requests.
    fn ask_server(&mut self, cx: &mut Context<Self>) {
        self.silent_since.get_or_insert_with(Instant::now);
        let core = self.core.read(cx);
        let is_here = core.is_same_computer();
        let status = core.rex().call(PROBE, json!({}));
        self.probe = Some(cx.spawn(async move |this, cx| {
            let status = status.await;
            // It fails when the window has closed.
            let _ = this.update(cx, |this, _| {
                this.probe = None;
                if let Ok(status) = status {
                    this.silent_since = None;
                    // Another process after a restart.
                    let pid = status["pid"].as_u64().filter(|_| is_here);
                    this.server = pid.map(|pid| pid as u32);
                }
            });
        }));
    }

    fn app(&self, cx: &App) -> AnyElement {
        let now = self.figures.now();
        let last = self.figures.last.as_ref();
        let memory = last.and_then(|last| last.app).map(|app| app.memory);
        let mut card = card()
            .child(self.live("Processor", percent(now.app), |rates| rates.app, cx))
            .child(plain("Memory", memory.map(size), cx))
            .child(self.live(
                "Frames per second",
                Some(format!("{:.0}", now.frames)),
                |rates| Some(rates.frames),
                cx,
            ));
        if self.server.is_some() {
            let title = "Processor, server";
            let memory = last.and_then(|last| last.server);
            let memory = memory.map(|server| size(server.memory));
            card = card
                .child(self.live(title, percent(now.server), |rates| rates.server, cx))
                .child(plain("Memory, server", memory, cx));
        }
        card_section("dinorex", card).into_any_element()
    }

    fn graphics(&self, window: &Window, cx: &App) -> AnyElement {
        let now = self.figures.now();
        let specs = window.gpu_specs();
        let gpu = self.figures.last.as_ref();
        let gpu = gpu.and_then(|last| last.gpu.as_ref());
        let is_software = specs.as_ref().is_some_and(|it| it.is_software_emulated);
        let driver = specs.as_ref();
        let driver = driver.map(|it| format!("{} {}", it.driver_name, it.driver_info));
        let mut card = card()
            .child(plain("Card", specs.map(|specs| specs.device_name), cx))
            .child(plain("Driver", driver, cx));
        if is_software {
            let about = "Drawing takes much of the processor. Look at the driver of the card.";
            card = card.child(setting_row("The processor draws, not a card").about(about));
        }
        card = match gpu {
            Some(gpu) => {
                let title = "Used by dinorex";
                let used = match gpu.worked {
                    Some(_) => self.live(title, percent(now.gpu), |rates| rates.gpu, cx),
                    None => plain(title, Some(NOT_SAID.to_owned()), cx),
                };
                let every = gpu.busy.map(|busy| format!("{busy} %"));
                let memory = gpu.memory.map_or(NOT_SAID.to_owned(), size);
                card.child(used)
                    .children(every.map(|busy| plain("Used by every program", Some(busy), cx)))
                    .child(plain("Memory of the card", Some(memory), cx))
            }
            None => card.child(
                setting_row("Use of the card").about("The driver of this card does not say it."),
            ),
        };
        card_section("Graphics", card).into_any_element()
    }

    /// The server of the page. The figures after it are those of every host.
    fn server(&self, cx: &App) -> AnyElement {
        let core = self.core.read(cx);
        let state = core.state();
        let status = match state.is_connected() {
            true => "Connected",
            false => "Not connected",
        };
        let answers = exchanges();
        let mut answers = answers.iter();
        let answer = answers.find(|it| it.method == PROBE && it.error.is_none());
        let silence = self.silent_since.map(|since| since.elapsed());
        let answer = match silence.filter(|silence| *silence > SILENCE) {
            Some(silence) => Some(format!("None for {} s", silence.as_secs())),
            None => answer.map(|answer| readable_time(answer.took)),
        };
        let revision = state.server.as_ref().map(|it| it.api_revision);
        let revision = revision.map(|theirs| format!("{theirs}, and dinorex {API_REVISION}"));
        let card = card()
            .child(plain(
                "Host",
                Some(hosts::name_of(core.host(), cx).into()),
                cx,
            ))
            .child(plain("Status", Some(status.to_owned()), cx))
            .child(plain("Time to answer", answer, cx))
            .child(plain("Revision of the API", revision, cx));
        card_section("Rex server", card).into_any_element()
    }

    fn network(&self, cx: &App) -> AnyElement {
        let traffic = self.figures.last.as_ref().map(|last| last.traffic);
        let received = readable_bytes(self.figures.now().received.into());
        let total = traffic.map(|traffic| readable_bytes(traffic.received as f64));
        let card = card()
            .child(self.live(
                "Received",
                Some(format!("{received}/s")),
                |rates| Some(rates.received),
                cx,
            ))
            .child(plain("Received since the start", total, cx));
        card_section(of_all("Network", cx), card).into_any_element()
    }

    fn api(&self, cx: &App) -> AnyElement {
        let traffic = self.figures.last.as_ref().map(|last| last.traffic);
        let count = |count: fn(&rex_client::Traffic) -> u64| {
            traffic.as_ref().map(|traffic| count(traffic).to_string())
        };
        let requests = exchanges();
        let requests = requests.iter().filter(|it| it.method != PROBE).take(SHOWN);
        let rows: Vec<_> = requests.map(|exchange| request(exchange, cx)).collect();
        let card = card()
            .child(plain("Requests", count(|it| it.requests), cx))
            .child(plain("Requests that failed", count(|it| it.failed), cx))
            .child(plain("Events", count(|it| it.events), cx))
            .children((!rows.is_empty()).then(|| div().py(px(8.)).children(rows)));
        card_section(of_all("Rex API", cx), card).into_any_element()
    }

    /// A figure with what it was in the last minute.
    fn live(
        &self,
        title: &'static str,
        value: Option<String>,
        of: fn(&Rates) -> Option<f32>,
        cx: &App,
    ) -> SettingRow {
        let values = self.figures.rates.iter();
        let values: Vec<_> = values.map(|rates| of(rates).unwrap_or_default()).collect();
        let chart = chart(&values, Theme::get(cx).palette.accent_solid);
        let value = figure(value, cx).w(px(84.)).text_right();
        let both = div().flex().items_center().gap(px(8.));
        setting_row(title).control(both.child(chart).child(value))
    }
}

fn of_all(title: &str, cx: &App) -> SharedString {
    match hosts::has_remote(cx) {
        true => format!("{title}, all hosts").into(),
        false => title.to_owned().into(),
    }
}

/// A bar for each second, the newest on the right.
fn chart(values: &[f32], color: Hsla) -> impl IntoElement {
    let most = values.iter().copied().fold(f32::EPSILON, f32::max);
    let bars = values.iter().map(|value| {
        div()
            .w(CHART / 60.)
            .h(relative(value / most))
            .min_h(px(1.))
            .bg(color)
    });
    let bars: Vec<_> = bars.collect();
    div()
        .flex()
        .items_end()
        .justify_end()
        .w(CHART)
        .h(CHART_HEIGHT)
        .children(bars)
}

fn figure(value: Option<String>, cx: &App) -> gpui::Div {
    div()
        .max_w(px(300.))
        .truncate()
        .text_role(TextRole::Row)
        .text_color(Theme::get(cx).surfaces.text_secondary)
        .child(value.unwrap_or_else(|| "–".to_owned()))
}

fn plain(title: &'static str, value: Option<String>, cx: &App) -> SettingRow {
    setting_row(title).control(figure(value, cx))
}

/// A line of the list: what was asked, how it went and how long it took.
fn request(exchange: &Exchange, cx: &App) -> impl IntoElement + use<> {
    let theme = Theme::get(cx);
    let (quiet, danger) = (theme.surfaces.text_secondary, theme.palette.danger);
    let error = exchange.error.clone();
    div()
        .flex()
        .gap(px(10.))
        .px(px(10.))
        .h(px(20.))
        .text_role(TextRole::Caption)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(SharedString::from(exchange.method.clone())),
        )
        .children(error.map(|error| div().text_color(danger).child(error)))
        .child(
            div()
                .w(px(64.))
                .text_right()
                .text_color(quiet)
                .child(readable_time(exchange.took)),
        )
}

fn percent(value: Option<f32>) -> Option<String> {
    Some(format!("{:.1} %", value?))
}

fn size(bytes: u64) -> String {
    readable_bytes(bytes as f64)
}

fn readable_time(time: Duration) -> String {
    let milliseconds = time.as_secs_f32() * 1000.;
    match milliseconds < 10. {
        true => format!("{milliseconds:.1} ms"),
        false => format!("{milliseconds:.0} ms"),
    }
}

impl Render for DiagnosticsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.is_seen = true;
        if self.reading.is_none() {
            self.start(window, cx);
        }
        div()
            .flex()
            .flex_col()
            .gap(px(22.))
            .child(self.app(cx))
            .child(self.graphics(window, cx))
            .child(self.server(cx))
            .child(self.network(cx))
            .child(self.api(cx))
    }
}
