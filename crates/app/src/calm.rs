//! Tells an answer from what the user was still typing, or clicking, when something new came.

use dinorex_ui::CALM;
use std::time::Instant;

/// Since when the user can see it, or the last key.
#[derive(Default)]
pub struct Calm(Option<Instant>);

impl Calm {
    pub fn begin(&mut self) {
        self.0 = Some(Instant::now());
    }

    pub fn has_begun(&self) -> bool {
        self.0.is_some()
    }

    pub fn is_calm(&self) -> bool {
        self.0.is_some_and(|since| since.elapsed() > CALM)
    }

    /// Call it for each key. Returns whether it was calm before this one.
    pub fn key(&mut self) -> bool {
        let was_calm = self.is_calm();
        if self.has_begun() {
            self.begin();
        }
        was_calm
    }
}
