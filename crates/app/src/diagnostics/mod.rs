//! Live figures: what dinorex and its server use, and what they say to each other.

mod gpu;
mod process;

pub use gpu::Gpu;
pub use process::Process;

use rex_client::Traffic;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How often the figures are read while they are on screen.
pub const EVERY: Duration = Duration::from_secs(1);
/// How many are kept: a minute.
const KEPT: usize = 60;

/// Everything that is counted at one moment.
#[derive(Clone, Debug)]
pub struct Counts {
    pub at: Instant,
    /// The frames that the window has drawn.
    pub frames: u64,
    pub app: Option<Process>,
    pub server: Option<Process>,
    pub gpu: Option<Gpu>,
    pub traffic: Traffic,
}

impl Counts {
    /// `server`: its process, when it is on this computer. It takes a few milliseconds.
    pub fn read(frames: u64, server: Option<u32>) -> Self {
        Self {
            at: Instant::now(),
            frames,
            app: Process::read(std::process::id()),
            server: server.and_then(Process::read),
            gpu: Gpu::read(),
            traffic: Traffic::now(),
        }
    }
}

/// What happened between two moments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rates {
    pub frames: f32,
    /// In percent of one core.
    pub app: Option<f32>,
    pub server: Option<f32>,
    /// In percent of the card.
    pub gpu: Option<f32>,
    /// Bytes in a second.
    pub received: f32,
    pub requests: f32,
}

impl Rates {
    pub fn between(before: &Counts, after: &Counts) -> Self {
        let time = after.at.duration_since(before.at).as_secs_f32().max(0.001);
        let count = |before: u64, after: u64| after.saturating_sub(before) as f32 / time;
        let share = |before: Option<Duration>, after: Option<Duration>| {
            let worked = after?.saturating_sub(before?);
            Some(worked.as_secs_f32() / time * 100.)
        };
        let worked = |process: &Option<Process>| process.map(|process| process.worked);
        let gpu = |gpu: &Option<Gpu>| gpu.as_ref().map(|gpu| gpu.worked);
        Self {
            frames: count(before.frames, after.frames),
            app: share(worked(&before.app), worked(&after.app)),
            server: share(worked(&before.server), worked(&after.server)),
            gpu: share(gpu(&before.gpu), gpu(&after.gpu)),
            received: count(before.traffic.received, after.traffic.received),
            requests: count(before.traffic.requests, after.traffic.requests),
        }
    }
}

/// The figures of the last minute.
#[derive(Default)]
pub struct Figures {
    pub last: Option<Counts>,
    pub rates: VecDeque<Rates>,
}

impl Figures {
    pub fn add(&mut self, counts: Counts) {
        if let Some(before) = &self.last {
            if self.rates.len() == KEPT {
                self.rates.pop_front();
            }
            self.rates.push_back(Rates::between(before, &counts));
        }
        self.last = Some(counts);
    }

    pub fn now(&self) -> Rates {
        self.rates.back().cloned().unwrap_or_default()
    }
}

/// `3.2 MB`.
pub fn readable_bytes(bytes: f64) -> String {
    let units = ["B", "kB", "MB", "GB"];
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1000. && unit + 1 < units.len() {
        value /= 1000.;
        unit += 1;
    }
    match unit == 0 || value >= 100. {
        true => format!("{value:.0} {}", units[unit]),
        false => format!("{value:.1} {}", units[unit]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(at: Instant, frames: u64, worked: u64) -> Counts {
        let app = Process {
            worked: Duration::from_millis(worked),
            memory: 1,
        };
        Counts {
            at,
            frames,
            app: Some(app),
            server: None,
            gpu: None,
            traffic: Traffic::default(),
        }
    }

    #[test]
    fn rates_are_for_a_second() {
        let start = Instant::now();
        let later = start + Duration::from_secs(2);
        let rates = Rates::between(&counts(start, 10, 0), &counts(later, 130, 500));
        assert_eq!((rates.frames, rates.app), (60., Some(25.)));
        assert_eq!((rates.server, rates.gpu), (None, None));
    }

    #[test]
    fn only_a_minute_is_kept() {
        let (mut figures, start) = (Figures::default(), Instant::now());
        for second in 0..100 {
            figures.add(counts(start + EVERY * second, 0, 0));
        }
        assert_eq!(figures.rates.len(), KEPT);
    }

    #[test]
    fn bytes_have_a_unit() {
        let texts = [0., 999., 1500., 123_456., 2e9].map(readable_bytes);
        assert_eq!(texts, ["0 B", "999 B", "1.5 kB", "123 kB", "2.0 GB"]);
    }
}
