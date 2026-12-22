//! Takes up the turns of every project as they are queued: each replica listens on one connection
//! for queued turns and also looks every few seconds, for a turn whose lease ran out or whose model
//! call's outcome can no longer come, and takes up each on a task of its own, a bounded number at
//! once.

use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgListener;
use tokio::sync::Semaphore;

use crate::ids::ProjectId;
use crate::platform::Platform;

use super::super::application::{Loop, claim_turn, take_up};
use super::super::domain::RENEW_SECONDS;
use super::super::ports::TurnStore;
use super::clock::TokioClock;
use super::postgres::TURNS_CHANNEL;

/// The most turns one replica takes up at once; a turn past it waits for the next look.
const TURNS_AT_ONCE: usize = 64;

/// Takes up turns until the process stops.
pub async fn serve_turns(platform: Platform, pool: PgPool) {
    let platform = Arc::new(platform);
    let room = Arc::new(Semaphore::new(TURNS_AT_ONCE));
    let mut listener = listening(&pool).await;
    loop {
        look(&platform, &room).await;
        let pause = tokio::time::sleep(Duration::from_secs(RENEW_SECONDS));
        match listener.as_mut() {
            Some(listener) => {
                tokio::select! {
                    _ = listener.recv() => {}
                    () = pause => {}
                }
            }
            None => pause.await,
        }
    }
}

/// A connection that hears each turn queued, or none when it cannot connect or listen: the
/// replica then only looks every few seconds, and still takes every turn up.
async fn listening(pool: &PgPool) -> Option<PgListener> {
    let mut listener = PgListener::connect_with(pool).await.ok()?;
    listener.listen(TURNS_CHANNEL).await.ok()?;
    Some(listener)
}

/// Takes up every queued or abandoned turn there is room for.
async fn look(platform: &Arc<Platform>, room: &Arc<Semaphore>) {
    let Ok(projects) = platform.agents.projects_with_turns().await else {
        return;
    };
    for project in projects {
        let Ok(permit) = Arc::clone(room).try_acquire_owned() else {
            return;
        };
        let platform = Arc::clone(platform);
        tokio::spawn(async move {
            take_project(&platform, &project).await;
            drop(permit);
        });
    }
}

/// Takes up the turns of `project` one after another until none is left or one fails.
async fn take_project(platform: &Platform, project: &ProjectId) {
    let turns = Loop {
        store: &platform.agents,
        platform,
        models: &platform.models,
        clock: &TokioClock,
    };
    while let Ok(Some(held)) = claim_turn(turns.store, project).await {
        if take_up(&turns, &held).await.is_err() {
            return;
        }
    }
}
