//! The system's monotonic clock, so a clock set back or forward never keeps a key set longer.

use std::time::Instant;

use super::super::domain::Moment;
use super::super::ports::Clock;

/// Seconds since egress started.
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    #[must_use]
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Moment {
        Moment(self.start.elapsed().as_secs())
    }
}
