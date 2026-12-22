//! Taking up turns: a replica claims a queued or abandoned turn under a lease, renews it while the
//! turn goes on, and the turn's writes are fenced by it, so a replica that lost it writes nothing
//! more and the turn goes on wherever it is taken up next.

use std::time::Duration;

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::super::domain::RENEW_SECONDS;
use super::super::ports::{Clock, Held, Models, TurnError, TurnStore};
use super::turn::Taken;
use super::{Loop, Modules, Stores};

/// Claims one queued or abandoned turn of `project`; no other replica gets it until its lease
/// runs out.
pub async fn claim_turn(
    store: &impl TurnStore,
    project: &ProjectId,
) -> Result<Option<Held>, StoreError> {
    store.claim(project).await
}

/// Renews the lease every `RENEW_SECONDS` until it is lost or cannot be renewed.
async fn renewing(store: &impl TurnStore, held: &Held) {
    loop {
        tokio::time::sleep(Duration::from_secs(RENEW_SECONDS)).await;
        if !matches!(store.renew(held).await, Ok(true)) {
            return;
        }
    }
}

/// Takes up the turn `held` holds, renewing its lease while it goes on.
///
/// # Errors
///
/// A store that failed, or the lease lost.
pub async fn take_up<S: Stores, P: Modules, M: Models, C: Clock>(
    turns: &Loop<'_, S, P, M, C>,
    held: &Held,
) -> Result<Taken, TurnError> {
    tokio::select! {
        taken = turns.take(held) => taken,
        () = renewing(turns.store, held) => Err(TurnError::Lost),
    }
}
