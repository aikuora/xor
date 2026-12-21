//! The clock a turn waits on before each retry: tokio's.

use std::time::Duration;

use super::super::ports::Clock;

pub struct TokioClock;

impl Clock for TokioClock {
    async fn sleep(&self, seconds: u32) {
        tokio::time::sleep(Duration::from_secs(u64::from(seconds))).await;
    }
}
