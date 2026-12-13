//! What sandbox's adapters of `conductor` share: handing a result to `conductor` to store.

use link::Link;
use serde::Serialize;

/// What `conductor` answers when it stored a result.
const STORED: u16 = 204;

/// Posts `result` to `path`; fails with why `conductor` did not store it.
pub async fn store(client: &Link, path: &str, result: &impl Serialize) -> Result<(), String> {
    let answer = client
        .post_json(path, result)
        .await
        .map_err(|error| error.to_string())?;
    (answer.status == STORED)
        .then_some(())
        .ok_or_else(|| format!("conductor answered {}", answer.status))
}
