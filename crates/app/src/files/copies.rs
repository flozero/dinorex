//! The copies on their way. One that takes long shows a notice with its progress.

use super::Transfers;
use crate::shell::Shell;
use crate::windows;
use dinorex_ui::{Notice, NoticeArea, NoticeKind};
use gpui::{App, AppContext, Context, Entity, Global, SharedString, Task, WindowHandle};
use rex_client::{BlockId, CopyProgress, TransferControl};
use std::time::{Duration, Instant};

const TOPIC: &str = "copies";
/// A copy that ends before that says nothing.
const LONG: Duration = Duration::from_millis(700);
const STEP: Duration = Duration::from_millis(200);

pub struct Copying {
    pub id: usize,
    /// Such as `Sending 3 Files`.
    pub title: SharedString,
    /// The pane it is for.
    block: Option<BlockId>,
    control: TransferControl,
    since: Instant,
    /// Its notice was closed: the user knows.
    is_quiet: bool,
}

#[derive(Default)]
pub struct Copies {
    running: Vec<Copying>,
    count: usize,
    showing: Option<Task<()>>,
    /// Where the notice is, while there is one.
    notices: Option<Notices>,
}

struct Notices(WindowHandle<Shell>);

struct Shared(Entity<Copies>);

impl Global for Shared {}

pub fn init(cx: &mut App) {
    let copies = cx.new(|_| Copies::default());
    cx.set_global(Shared(copies));
}

pub fn shared(cx: &App) -> &Entity<Copies> {
    &cx.global::<Shared>().0
}

/// Follows a copy until it ends. The one who started it tells how it ended.
pub fn follow(
    title: impl Into<SharedString>,
    block: Option<BlockId>,
    control: TransferControl,
    cx: &mut App,
) {
    let copies = shared(cx).clone();
    copies.update(cx, |copies, cx| {
        copies.count += 1;
        let id = copies.count;
        copies.running.push(Copying {
            id,
            title: title.into(),
            block,
            control: control.clone(),
            since: Instant::now(),
            is_quiet: false,
        });
        copies.show_long_ones(cx);
        cx.notify();
        cx.spawn(async move |copies, cx| {
            let mut control = control;
            while control.changed().await.is_some() {
                cx.background_executor().timer(STEP).await;
            }
            let _ = copies.update(cx, |copies, cx| copies.end(id, cx));
        })
        .detach();
    });
}

impl Copying {
    pub fn progress(&self) -> CopyProgress {
        self.control.progress()
    }

    /// From 0 to 100, once the size is known.
    pub fn percent(&self) -> Option<u8> {
        percent(self.progress())
    }

    pub fn cancel(&self) {
        self.control.cancel();
    }

    fn is_long(&self) -> bool {
        self.since.elapsed() >= LONG
    }
}

fn percent(progress: CopyProgress) -> Option<u8> {
    Some((progress.fraction()? * 100.) as u8)
}

/// Such as `12.4 MB of 80 MB`.
fn done_of(progress: CopyProgress) -> Option<String> {
    let total = progress.total_bytes;
    (total > 0).then(|| format!("{} of {}", size(progress.bytes.min(total)), size(total)))
}

/// Such as `12.4 MB`.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "kB", "MB", "GB", "TB"];
    let (mut size, mut unit) = (bytes as f64, 0);
    while size >= 999.5 && unit < UNITS.len() - 1 {
        size /= 1000.;
        unit += 1;
    }
    match unit {
        0 => format!("{bytes} bytes"),
        _ if size < 9.95 => format!("{size:.1} {}", UNITS[unit]),
        _ => format!("{size:.0} {}", UNITS[unit]),
    }
}

impl Copies {
    pub fn running(&self) -> &[Copying] {
        &self.running
    }

    /// How far the first long copy for this pane is, if there is one.
    pub fn percent_for(&self, block: &BlockId) -> Option<u8> {
        let mut long = self.running.iter().filter(|copy| copy.is_long());
        let copy = long.find(|copy| copy.block.as_ref() == Some(block))?;
        Some(copy.percent().unwrap_or(0))
    }

    pub fn cancel(&self, id: usize) {
        if let Some(copy) = self.running.iter().find(|copy| copy.id == id) {
            copy.cancel();
        }
    }

    fn end(&mut self, id: usize, cx: &mut Context<Self>) {
        self.running.retain(|copy| copy.id != id);
        if self.running.is_empty() {
            self.showing = None;
            self.hide_notice(cx);
        }
        cx.notify();
    }

    fn show_long_ones(&mut self, cx: &mut Context<Self>) {
        if self.showing.is_some() {
            return;
        }
        self.showing = Some(cx.spawn(async move |copies, cx| {
            loop {
                cx.background_executor().timer(STEP).await;
                if copies.update(cx, |copies, cx| copies.show(cx)).is_err() {
                    return;
                }
            }
        }));
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        match self.notices.as_ref().map(|shown| shown.is_open(cx)) {
            Some(Some(true)) | None => {}
            // Its window has gone: another one goes on with it.
            Some(None) => self.notices = None,
            // The user has closed it.
            Some(Some(false)) => {
                self.notices = None;
                for copy in &mut self.running {
                    copy.is_quiet = true;
                }
            }
        }
        let running = self.running.iter();
        let long: Vec<_> = running
            .filter(|copy| copy.is_long() && !copy.is_quiet)
            .collect();
        match notice(&long) {
            Some(notice) => {
                if self.notices.is_none() {
                    let window = windows::last(cx).and_then(|window| window.downcast::<Shell>());
                    self.notices = window.map(Notices);
                }
                if let Some(notices) = &self.notices {
                    notices.update(cx, |notices, cx| notices.show(notice, cx));
                }
            }
            None => self.hide_notice(cx),
        }
        cx.notify();
    }

    fn hide_notice(&mut self, cx: &mut Context<Self>) {
        if let Some(notices) = self.notices.take() {
            notices.update(cx, |notices, cx| notices.dismiss_topic(TOPIC, cx));
        }
    }
}

fn notice(copies: &[&Copying]) -> Option<Notice> {
    let mut all = CopyProgress::default();
    for copy in copies {
        let progress = copy.progress();
        all.bytes += progress.bytes;
        all.total_bytes += progress.total_bytes;
        all.files += progress.files;
        all.total_files += progress.total_files;
    }
    let title = match copies {
        [] => return None,
        [copy] => copy.title.clone(),
        copies => format!("{} Copies", copies.len()).into(),
    };
    let notice = Notice::new(NoticeKind::Busy(percent(all)), title).about(TOPIC);
    let notice = match done_of(all) {
        Some(done) => notice.detail(done),
        None => notice,
    };
    Some(match copies {
        [copy] => {
            let control = copy.control.clone();
            notice.button("Cancel", move |_, _| control.cancel())
        }
        _ => notice.button("Show…", |window, cx| {
            crate::actions::dispatch("dinorex.transfers.show", window, cx)
        }),
    })
}

impl Notices {
    /// Acts on the notices of the window that shows the copies.
    fn update(
        &self,
        cx: &mut App,
        act: impl FnOnce(&mut NoticeArea, &mut Context<NoticeArea>) + 'static,
    ) {
        let window = self.0;
        // It can be in the middle of an update.
        cx.defer(move |cx| {
            // It fails only when the window has just closed.
            let _ = window.update(cx, |shell, _, cx| {
                let notices = shell.workspace.read(cx).notices().clone();
                notices.update(cx, act);
            });
        });
    }

    /// `None` when the window has closed.
    fn is_open(&self, cx: &App) -> Option<bool> {
        let shell = self.0.read(cx).ok()?;
        let notices = shell.workspace.read(cx).notices();
        Some(notices.read(cx).has_topic(TOPIC))
    }
}

/// The list opens from the header of a pane too.
pub fn show_transfers(
    w: &mut crate::workspace::Workspace,
    window: &mut gpui::Window,
    cx: &mut Context<crate::workspace::Workspace>,
) {
    let page = Transfers::new(w, window, cx);
    w.toggle_page(page, None, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        let read = [0, 999, 1000, 1234, 9999, 12_400_000, 999_600, 5_000_000_000];
        let read = read.map(size);
        assert_eq!(
            read,
            [
                "0 bytes",
                "999 bytes",
                "1.0 kB",
                "1.2 kB",
                "10 kB",
                "12 MB",
                "1.0 MB",
                "5.0 GB"
            ]
        );
    }

    #[test]
    fn progress_is_told_once_the_size_is_known() {
        let mut progress = CopyProgress::default();
        assert_eq!((percent(progress), done_of(progress)), (None, None));
        (progress.bytes, progress.total_bytes) = (2_000_000, 8_000_000);
        assert_eq!(percent(progress), Some(25));
        assert_eq!(done_of(progress).unwrap(), "2.0 MB of 8.0 MB");
    }
}
