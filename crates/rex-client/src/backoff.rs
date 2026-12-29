use std::time::Duration;

/// How long a client waits before it connects again: twice as long after each attempt.
#[derive(Clone, Copy, Debug)]
pub struct Waits {
    pub first: Duration,
    pub longest: Duration,
    /// A connection that has lasted this long did work: the next wait is the first one again.
    pub worked: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Waits {
            first: Duration::from_millis(250),
            longest: Duration::from_secs(5),
            worked: Duration::from_secs(2),
        }
    }
}

/// The time to wait before each new attempt.
#[derive(Debug, Default)]
pub(crate) struct Backoff {
    waits: Waits,
    attempts: u32,
}

impl Backoff {
    pub fn new(waits: Waits) -> Self {
        Backoff { waits, attempts: 0 }
    }

    pub fn next(&mut self) -> Duration {
        let factor = 2u32.saturating_pow(self.attempts);
        self.attempts = self.attempts.saturating_add(1);
        let wait = self.waits.first.saturating_mul(factor);
        wait.min(self.waits.longest)
    }

    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    /// A connection has ended after this long. A host that accepts it and then closes it at once
    /// must not be asked again and again. The server of this computer can be.
    pub fn connected_for(&mut self, time: Duration, is_here: bool) {
        if is_here || time >= self.waits.worked {
            self.attempts = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_up_to_the_limit_until_a_connection_works() {
        let waits = Waits::default();
        let mut backoff = Backoff::new(waits);
        let mut found = Vec::new();
        for _ in 0..7 {
            found.push(backoff.next().as_millis());
        }
        assert_eq!(found, [250, 500, 1000, 2000, 4000, 5000, 5000]);
        for _ in 0..100 {
            assert_eq!(backoff.next(), waits.longest);
        }
        backoff.connected_for(waits.worked / 2, false);
        assert_eq!(backoff.next(), waits.longest);
        backoff.connected_for(waits.worked, false);
        assert_eq!(backoff.next(), waits.first);
    }

    #[test]
    fn the_server_of_this_computer_is_asked_again_soon() {
        let mut backoff = Backoff::default();
        for _ in 0..10 {
            backoff.connected_for(Duration::ZERO, true);
            assert_eq!(backoff.next(), Waits::default().first);
        }
    }
}
