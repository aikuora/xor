//! A project process's rounds: its runs and its builds at once, so taking a run never waits on a
//! build that compiles, until both have been idle a while. Each round takes every run admitted,
//! asks for a build when none is under way, once a poll interval after `conductor` last had none,
//! and waits for the build, a run's end or the poll interval, whichever comes first.

use std::future::{Future, pending};
use std::pin::Pin;
use std::time::{Duration, Instant};

/// How long a project process with no run in flight and no build under way waits for more work
/// before it exits.
pub const IDLE_LIMIT: Duration = Duration::from_secs(30);

/// A project's runs, as many at once as its process admits.
pub trait Runs {
    /// Takes every run admitted; whether it took any. A failure leaves the run where `conductor`
    /// holds it, and the next round asks again.
    fn take_admitted(&mut self) -> impl Future<Output = bool>;

    /// Waits for a run in flight to end; with none in flight, it never returns.
    fn one_ended(&mut self) -> impl Future<Output = ()>;

    /// Whether any run is in flight.
    fn any_in_flight(&self) -> bool;
}

/// A project's builds, one at a time.
pub trait Builds {
    /// Builds the next version, if any; whether there was one. A failure leaves the build where
    /// `conductor` holds it.
    fn build_next(&self) -> impl Future<Output = bool>;
}

/// The build under way: asking for one, or compiling and reading it.
type Building<'a> = Pin<Box<dyn Future<Output = bool> + 'a>>;

/// Serves the project's runs and builds round after round, each round waiting at most `poll`;
/// returns once, for `idle`, it took no run and built nothing, with no run in flight and no build
/// under way.
pub async fn serve(mut runs: impl Runs, builds: &impl Builds, poll: Duration, idle: Duration) {
    let mut building: Option<Building<'_>> = None;
    let mut ask_build = Instant::now();
    let mut busy = Instant::now();
    loop {
        if runs.take_admitted().await {
            busy = Instant::now();
        }
        if building.is_none() && Instant::now() >= ask_build {
            building = Some(Box::pin(builds.build_next()));
        }
        tokio::select! {
            // The build first, so a round woken by a run's end still drives it.
            biased;
            built = under_way(&mut building) => {
                building = None;
                if built {
                    busy = Instant::now();
                } else {
                    ask_build = Instant::now() + poll;
                }
            }
            () = runs.one_ended() => {}
            () = tokio::time::sleep(poll) => {}
        }
        if runs.any_in_flight() {
            busy = Instant::now();
        } else if building.is_none() && busy.elapsed() > idle {
            return;
        }
    }
}

/// The build under way, once it ends; with none, it never returns.
async fn under_way(building: &mut Option<Building<'_>>) -> bool {
    match building {
        Some(build) => build.await,
        None => pending().await,
    }
}

#[cfg(test)]
mod tests;
