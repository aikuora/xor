use std::collections::VecDeque;
use std::future::{Future, ready};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::{Barrier, Semaphore};

use super::super::domain::{
    Answer, Asked, Decision, Ended, Outcome, RUN_LIMITS, Request, ToolRun, Tools, Work,
};
use super::*;

/// The longest any test waits for runs to end; only a run that never ends reaches it.
const BOUND: Duration = Duration::from_secs(10);

/// `conductor`'s queue of runs, which counts each time it is asked, and what was reported.
#[derive(Clone, Default)]
struct FakeWork {
    queued: Arc<Mutex<VecDeque<Work>>>,
    asked: Arc<AtomicUsize>,
    reported: Arc<Mutex<Vec<(String, Finished)>>>,
}

impl FakeWork {
    fn queue(runs: usize) -> Self {
        let work = Self::default();
        work.queued
            .lock()
            .unwrap()
            .extend((0..runs).map(|run| self::work(&format!("run-{run}"))));
        work
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn reported(&self) -> Vec<(String, Finished)> {
        self.reported.lock().unwrap().clone()
    }
}

impl WorkSource for FakeWork {
    fn next(&self) -> impl Future<Output = Result<Option<Work>, PortError>> + Send {
        self.asked.fetch_add(1, Ordering::SeqCst);
        ready(Ok(self.queued.lock().unwrap().pop_front()))
    }

    fn report(
        &self,
        run_id: &str,
        finished: Finished,
    ) -> impl Future<Output = Result<(), PortError>> + Send {
        self.reported
            .lock()
            .unwrap()
            .push((run_id.to_owned(), finished));
        ready(Ok(()))
    }
}

/// A runtime whose tool asks for one call, makes it, and returns the answer's body.
struct OneCall;

impl ToolRuntime for OneCall {
    async fn run<C: CallRoute, E: Egress>(
        &self,
        work: &Work,
        exits: Exits<C, E>,
    ) -> Result<ToolRun, PortError> {
        let asked = Asked {
            sequence: 1,
            endpoint: "notes.create".to_owned(),
            body: work.input.clone(),
        };
        let Ok(Decision::Send(request)) = exits.calls.ask(&work.run_id, &asked).await else {
            return Err(PortError("refused".to_owned()));
        };
        let answer = exits.egress.send(&request, asked.body).await;
        Ok(ToolRun {
            ended: Ended::Returned(answer.map(|answer| answer.body)),
            startup_micros: 5,
        })
    }
}

/// A runtime whose runs end only once all of them have started, so they end only if they run at
/// once.
struct Together(Barrier);

impl ToolRuntime for Together {
    async fn run<C: CallRoute, E: Egress>(
        &self,
        work: &Work,
        _: Exits<C, E>,
    ) -> Result<ToolRun, PortError> {
        self.0.wait().await;
        Ok(answered(work))
    }
}

/// A runtime whose runs each end only once the test lets one more end.
#[derive(Clone)]
struct Held(Arc<Semaphore>);

impl Held {
    fn new() -> Self {
        Self(Arc::new(Semaphore::new(0)))
    }
}

impl ToolRuntime for Held {
    async fn run<C: CallRoute, E: Egress>(
        &self,
        work: &Work,
        _: Exits<C, E>,
    ) -> Result<ToolRun, PortError> {
        let permit = self.0.acquire().await;
        permit.map_err(|_| PortError("closed".to_owned()))?.forget();
        Ok(answered(work))
    }
}

fn answered(work: &Work) -> ToolRun {
    ToolRun {
        ended: Ended::Returned(Ok(work.input.clone())),
        startup_micros: 1,
    }
}

#[derive(Clone)]
struct FakeCalls;

impl CallRoute for FakeCalls {
    fn ask(
        &self,
        run_id: &str,
        asked: &Asked,
    ) -> impl Future<Output = Result<Decision, String>> + Send {
        ready(Ok(Decision::Send(Request {
            project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
            run_id: run_id.to_owned(),
            step_id: "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b".to_owned(),
            sequence: asked.sequence,
            connector: "notes".to_owned(),
            endpoint: "create".to_owned(),
            method: "POST".to_owned(),
            path: "/notes".to_owned(),
            declaration: None,
            facts: String::new(),
        })))
    }
}

#[derive(Clone)]
struct FakeEgress;

impl Egress for FakeEgress {
    fn send(
        &self,
        _: &Request,
        body: String,
    ) -> impl Future<Output = Result<Answer, String>> + Send {
        ready(Ok(Answer { status: 201, body }))
    }
}

fn work(run_id: &str) -> Work {
    Work {
        run_id: run_id.to_owned(),
        tool: "add_note".to_owned(),
        input: "{\"text\":\"hello\"}".to_owned(),
        tools: Tools::Missing,
    }
}

/// At most `runs` runs at once, within a budget of `memory_runs` runs' memory.
fn bounds(runs: usize, memory_runs: usize) -> Parallelism {
    Parallelism::new(runs, memory_runs * RUN_LIMITS.memory_bytes, RUN_LIMITS).unwrap()
}

fn running<T: ToolRuntime + 'static>(
    work: &FakeWork,
    runtime: T,
    bounds: Parallelism,
) -> Running<FakeWork, T, FakeCalls, FakeEgress> {
    let ports = Ports {
        work: work.clone(),
        runtime,
        exits: Exits {
            calls: FakeCalls,
            egress: FakeEgress,
        },
    };
    Running::new(ports, bounds)
}

/// Waits, within `BOUND`, for `count` runs of `running` to end.
async fn ended<T: ToolRuntime + 'static>(
    running: &mut Running<FakeWork, T, FakeCalls, FakeEgress>,
    count: usize,
) {
    let ending = async {
        for _ in 0..count {
            running.ended().await;
        }
    };
    assert!(
        tokio::time::timeout(BOUND, ending).await.is_ok(),
        "{count} runs did not end"
    );
}

#[tokio::test]
async fn without_work_it_does_nothing() {
    let work = FakeWork::default();
    let mut running = running(&work, OneCall, bounds(4, 4));
    assert_eq!(running.take().await.unwrap(), 0);
    assert_eq!(running.in_flight(), 0);
    assert_eq!(work.reported(), []);
}

#[tokio::test]
async fn runs_the_tool_and_reports_its_output() {
    let work = FakeWork::queue(1);
    let mut running = running(&work, OneCall, bounds(4, 4));
    assert_eq!(running.take().await.unwrap(), 1);
    ended(&mut running, 1).await;
    let reported = work.reported();
    let (run, finished) = &reported[0];
    assert_eq!(run, "run-0");
    assert_eq!(finished.outcome, Outcome::Succeeded);
    assert_eq!(finished.output, "{\"text\":\"hello\"}");
    assert_eq!(finished.startup_micros, 5);
    assert_eq!(running.in_flight(), 0);
}

/// Quality attribute 10: at least 50 tool calls running at once in one project.
#[tokio::test]
async fn as_many_runs_as_the_bounds_admit_are_in_flight_at_once() {
    const AT_ONCE: usize = 50;
    let work = FakeWork::queue(AT_ONCE);
    let runtime = Together(Barrier::new(AT_ONCE));
    let mut running = running(&work, runtime, bounds(AT_ONCE, AT_ONCE));
    assert_eq!(running.take().await.unwrap(), AT_ONCE);
    assert_eq!(running.in_flight(), AT_ONCE);
    ended(&mut running, AT_ONCE).await;
    let reported = work.reported();
    assert_eq!(reported.len(), AT_ONCE);
    assert!(
        reported
            .iter()
            .all(|(_, finished)| finished.outcome == Outcome::Succeeded)
    );
}

#[tokio::test]
async fn a_run_past_the_runs_or_the_memory_bound_waits_and_starts_once_one_ends() {
    for bounds in [bounds(2, 8), bounds(8, 2)] {
        let work = FakeWork::queue(3);
        let runtime = Held::new();
        let mut running = running(&work, runtime.clone(), bounds);
        assert_eq!(running.take().await.unwrap(), 2);
        assert_eq!(running.take().await.unwrap(), 0);
        assert_eq!(work.asked(), 2, "the third run was asked for with no room");
        assert_eq!(work.reported(), []);
        runtime.0.add_permits(1);
        ended(&mut running, 1).await;
        assert_eq!(running.take().await.unwrap(), 1);
        assert_eq!(work.asked(), 3);
        runtime.0.add_permits(2);
        ended(&mut running, 2).await;
        let reported = work.reported();
        assert_eq!(reported.len(), 3);
        assert!(
            reported
                .iter()
                .all(|(_, finished)| finished.outcome == Outcome::Succeeded)
        );
    }
}
