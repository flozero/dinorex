//! A program can ask for notifications in a loop: each topic changes at most once per second.

use super::Topic;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const BETWEEN: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Pace(HashMap<Topic, Instant>);

impl Pace {
    /// How long to wait before the next change of this topic.
    pub fn wait(&mut self, topic: &Topic, now: Instant) -> Duration {
        self.0.retain(|_, last| now.duration_since(*last) < BETWEEN);
        let last = self.0.get(topic);
        last.map_or(Duration::ZERO, |last| BETWEEN - now.duration_since(*last))
    }

    pub fn changed(&mut self, topic: &Topic, now: Instant) {
        self.0.insert(topic.clone(), now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_topic_waits_and_the_others_do_not() {
        let start = Instant::now();
        let mut pace = Pace::default();
        assert_eq!(pace.wait(&Topic::Crowd, start), Duration::ZERO);
        pace.changed(&Topic::Crowd, start);
        let later = start + BETWEEN / 4;
        assert_eq!(pace.wait(&Topic::Crowd, later), BETWEEN * 3 / 4);
        let other = Topic::Said(crate::hosts::HERE, rex_client::BlockId::new("a"));
        assert_eq!(pace.wait(&other, later), Duration::ZERO);
        assert_eq!(pace.wait(&Topic::Crowd, start + BETWEEN), Duration::ZERO);
    }
}
