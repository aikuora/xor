//! A pause of a fixed length between reads of a version.

use std::time::Duration;

use super::super::ports::Pause;

pub struct Sleep(pub Duration);

impl Pause for Sleep {
    async fn pause(&self) {
        tokio::time::sleep(self.0).await;
    }
}
