use std::future::{pending, ready};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::Notify;

use super::*;

/// How long a round waits here when nothing happens.
const POLL: Duration = Duration::from_millis(1);
/// The longest a test waits for the rounds to reach a point; only a loop that is stuck reaches it.
const BOUND: Duration = Duration::from_secs(10);

/// A project's runs in `conductor`: each run taken ends and is reported at once, and a run may be
/// held in flight instead.
#[derive(Clone, Default)]
struct Queue {
    queued: Arc<Mutex<usize>>,
    /// Told of each run taken and reported.
    reported: Arc<Notify>,
    /// The rounds so far, and told of each.
    rounds: Arc<AtomicUsize>,
    round: Arc<Notify>,
    in_flight: Arc<AtomicBool>,
    /// How many more rounds a run's end wakes at once.
    ends: Arc<AtomicUsize>,
}

impl Runs for Queue {
    fn take_admitted(&mut self) -> impl Future<Output = bool> {
        self.rounds.fetch_add(1, Ordering::SeqCst);
        self.round.notify_one();
        let mut queued = self.queued.lock().unwrap();
        if *queued == 0 {
            return ready(false);
        }
        *queued -= 1;
        self.reported.notify_one();
        ready(true)
    }

    async fn one_ended(&mut self) {
        let more = self
            .ends
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |ends| {
                ends.checked_sub(1)
            });
        if more.is_err() {
            pending::<()>().await;
        }
    }

    fn any_in_flight(&self) -> bool {
        self.in_flight.load(Ordering::SeqCst)
    }
}

impl Queue {
    /// Waits for `count` more rounds than there were when it was called.
    fn rounds(&self, count: usize) -> impl Future<Output = ()> {
        let until = self.rounds.load(Ordering::SeqCst) + count;
        async move {
            let mut round = self.round.notified();
            while self.rounds.load(Ordering::SeqCst) < until {
                round.await;
                round = self.round.notified();
            }
        }
    }
}

/// One build, which compiles until the test lets it end; after it, there is none.
#[derive(Default)]
struct Held {
    started: Notify,
    release: Notify,
    built: AtomicBool,
}

impl Builds for Held {
    async fn build_next(&self) -> bool {
        if self.built.load(Ordering::SeqCst) {
            // As `conductor` would, so a loop that asks again at once still lets the test go on.
            tokio::task::yield_now().await;
            return false;
        }
        self.started.notify_one();
        self.release.notified().await;
        self.built.store(true, Ordering::SeqCst);
        true
    }
}

/// No build, after a moment asking `conductor` for one.
#[derive(Default)]
struct NoBuild {
    asked: AtomicUsize,
}

impl Builds for NoBuild {
    async fn build_next(&self) -> bool {
        self.asked.fetch_add(1, Ordering::SeqCst);
        tokio::task::yield_now().await;
        false
    }
}

#[tokio::test]
async fn a_queued_run_is_taken_and_reported_while_a_build_is_under_way() {
    let runs = Queue::default();
    let builds = Held::default();
    let check = async {
        builds.started.notified().await;
        *runs.queued.lock().unwrap() += 1;
        runs.reported.notified().await;
        assert!(
            !builds.built.load(Ordering::SeqCst),
            "the run waited for the build"
        );
        builds.release.notify_one();
    };
    tokio::select! {
        () = serve(runs.clone(), &builds, POLL, BOUND) => panic!("it stopped with a build under way"),
        checked = tokio::time::timeout(BOUND, check) => {
            assert!(checked.is_ok(), "no run was taken while the build was under way");
        }
    }
}

#[tokio::test]
async fn it_idles_out_only_once_its_build_has_ended_and_no_run_is_in_flight() {
    let runs = Queue::default();
    let builds = Held::default();
    let serving = serve(runs.clone(), &builds, POLL, Duration::ZERO);
    tokio::pin!(serving);
    let busy = async {
        builds.started.notified().await;
        runs.rounds(3).await;
        runs.in_flight.store(true, Ordering::SeqCst);
        builds.release.notify_one();
        runs.rounds(3).await;
        assert!(builds.built.load(Ordering::SeqCst));
    };
    tokio::select! {
        () = &mut serving => panic!("it idled out with a build under way or a run in flight"),
        checked = tokio::time::timeout(BOUND, busy) => assert!(checked.is_ok(), "the rounds stopped"),
    }
    runs.in_flight.store(false, Ordering::SeqCst);
    let idled = tokio::time::timeout(BOUND, serving).await;
    assert!(idled.is_ok(), "it did not idle out once both were idle");
}

#[tokio::test]
async fn with_no_build_in_conductor_it_asks_for_one_again_only_after_the_interval() {
    let runs = Queue::default();
    runs.ends.store(5, Ordering::SeqCst);
    let builds = NoBuild::default();
    tokio::select! {
        () = serve(runs.clone(), &builds, BOUND, BOUND) => panic!("it stopped with a run ending"),
        waited = tokio::time::timeout(BOUND, runs.rounds(6)) => assert!(waited.is_ok(), "the rounds stopped"),
    }
    assert_eq!(builds.asked.load(Ordering::SeqCst), 1);
}
