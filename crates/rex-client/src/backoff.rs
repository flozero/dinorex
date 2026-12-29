use std::time::Duration;

const FIRST: Duration = Duration::from_millis(250);
const MAX: Duration = Duration::from_secs(5);
const STABLE: Duration = Duration::from_secs(5);

/// The time to wait before each new attempt: 0.25 s, then twice as long each time, up to 5 s.
#[derive(Debug, Default)]
pub(crate) struct Backoff {
    attempts: u32,
}

impl Backoff {
    pub fn next(&mut self) -> Duration {
        let factor = 2u32.saturating_pow(self.attempts);
        self.attempts = self.attempts.saturating_add(1);
        FIRST.saturating_mul(factor).min(MAX)
    }

    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    /// A connection has ended after this long. A server that accepts it and then closes it at
    /// once must not be asked faster and faster.
    pub fn connected_for(&mut self, time: Duration) {
        if time >= STABLE {
            self.attempts = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_up_to_the_limit_until_a_connection_lasts() {
        let mut backoff = Backoff::default();
        let mut waits = Vec::new();
        for _ in 0..7 {
            waits.push(backoff.next().as_millis());
        }
        assert_eq!(waits, [250, 500, 1000, 2000, 4000, 5000, 5000]);
        for _ in 0..100 {
            assert_eq!(backoff.next(), MAX);
        }
        backoff.connected_for(STABLE / 2);
        assert_eq!(backoff.next(), MAX);
        backoff.connected_for(STABLE);
        assert_eq!(backoff.next(), FIRST);
    }
}
