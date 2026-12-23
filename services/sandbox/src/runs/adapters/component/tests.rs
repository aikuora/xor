//! Components written by hand in the WebAssembly text format, each with a `run` export that
//! behaves as one attack on a run's limits, its calls or the runs beside it: it computes forever,
//! loops on connector calls, waits on a call that never answers, exhausts memory, asks for calls
//! `conductor` refuses, replays or makes wait, or looks for what another run left. The time limit
//! is a fraction of a second here, so no test waits for the production one.

use std::future::{Future, pending, ready};
use std::path::PathBuf;

use tokio::sync::{Barrier, Notify};

use super::super::super::domain::{Answer, Asked, Decision, RUN_MEMORY_MAX_BYTES, Request, Stop};
use super::*;
use crate::keys::{KEY_BYTES, Key};

mod kept;
mod versions;

const RUN: &str = "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22";
/// The version every run of a test's one component names, and that component's SHA-256 as the
/// runtime caches it.
const VERSION: &str = "7d1e0c52-3f9a-4b6e-9a0d-1c2b3d4e5f60";
const SHA256: &str = "9f2c1d0e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f10";
/// The time limit of most runs here, in milliseconds.
const LIMIT_MILLIS: u64 = 200;
/// The time limit of a run that computes beside others, long enough that they end well before it
/// is stopped.
const BESIDE_LIMIT_MILLIS: u64 = 1_000;
/// The longest a test waits for a run to reach a point it signals.
const BOUND: Duration = Duration::from_secs(10);

/// A component of the `project` world whose core `run` function has `body`. The connector's `call`
/// is imported as `$call`; memory holds `notes.create` at 100 (12 bytes), `{}` at 120 (2 bytes),
/// `notes.list` at 130 (10 bytes) and `notes.admin` at 150 (11 bytes); `run` returns its result
/// through the area at 0, and `$call` writes its own at 200.
fn component(body: &str) -> String {
    format!(
        r#"(component
  (import "xor:tool/connector@0.2.0" (instance $connector
    (type $answer (record (field "status" u16) (field "body" string)))
    (export "answer" (type $a (eq $answer)))
    (export "call" (func (param "endpoint" string) (param "request" string)
      (result (result $a (error string)))))))
  (core module $libc
    (memory (export "memory") 1)
    (func (export "realloc") (param i32 i32 i32 i32) (result i32) (i32.const 4096)))
  (core instance $libc (instantiate $libc))
  (core func $call (canon lower (func $connector "call")
    (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (core module $project
    (import "libc" "memory" (memory 1))
    (import "host" "call" (func $call (param i32 i32 i32 i32 i32)))
    (data (i32.const 100) "notes.create")
    (data (i32.const 120) "{{}}")
    (data (i32.const 130) "notes.list")
    (data (i32.const 150) "notes.admin")
    (func (export "manifest") (result i32) unreachable)
    (func (export "run") (param i32 i32 i32 i32) (result i32)
      {body}))
  (core instance $project (instantiate $project
    (with "libc" (instance $libc))
    (with "host" (instance (export "call" (func $call))))))
  (func (export "manifest") (result string)
    (canon lift (core func $project "manifest")
      (memory (core memory $libc "memory")) (realloc (core func $libc "realloc"))))
  (func (export "run") (param "tool" string) (param "input" string)
    (result (result string (error string)))
    (canon lift (core func $project "run")
      (memory (core memory $libc "memory")) (realloc (core func $libc "realloc")))))"#
    )
}

/// Returns `Ok("{}")`.
const ANSWER: &str = "(i32.store8 (i32.const 0) (i32.const 0)) \
    (i32.store (i32.const 4) (i32.const 120)) (i32.store (i32.const 8) (i32.const 2)) \
    (i32.const 0)";

/// Calls the endpoint of `length` bytes at `address` with the request `{}`.
fn call(address: u32, length: u32) -> String {
    format!(
        "(call $call (i32.const {address}) (i32.const {length}) (i32.const 120) (i32.const 2) (i32.const 200))"
    )
}

/// `conductor`'s call route, which remembers each call asked, refuses `notes.admin`, decides the
/// endpoints it was told to as it was told, and sends any other call.
#[derive(Clone, Default)]
struct Route {
    asked: Arc<Mutex<Vec<(u32, String)>>>,
    decides: Arc<Mutex<HashMap<String, Decision>>>,
}

impl Route {
    /// A route that decides each call to `endpoint` as `decision`.
    fn deciding(endpoint: &str, decision: Decision) -> Self {
        let route = Self::default();
        route
            .decides
            .lock()
            .unwrap()
            .insert(endpoint.to_owned(), decision);
        route
    }
}

impl CallRoute for Route {
    fn ask(
        &self,
        run_id: &str,
        asked: &Asked,
    ) -> impl Future<Output = Result<Decision, String>> + Send {
        let endpoint = asked.endpoint.clone();
        self.asked
            .lock()
            .unwrap()
            .push((asked.sequence, endpoint.clone()));
        if endpoint == "notes.admin" {
            return ready(Ok(Decision::Refused("not_used".to_owned())));
        }
        if let Some(decision) = self.decides.lock().unwrap().get(&endpoint) {
            return ready(Ok(decision.clone()));
        }
        let (connector, name) = endpoint.split_once('.').unwrap();
        ready(Ok(Decision::Send(Request {
            project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
            run_id: run_id.to_owned(),
            step_id: "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b".to_owned(),
            sequence: asked.sequence,
            connector: connector.to_owned(),
            endpoint: name.to_owned(),
            method: "POST".to_owned(),
            path: "/notes".to_owned(),
            declaration: None,
            facts: String::new(),
        })))
    }
}

/// `egress`, which remembers the sequence of each call sent, tells the test of it, and answers it
/// after letting other tasks run, as `held` says.
#[derive(Clone, Default)]
struct Gate {
    sent: Arc<Mutex<Vec<u32>>>,
    called: Arc<Notify>,
    held: Held,
}

/// How long `Gate` holds a call's answer.
#[derive(Clone, Default)]
enum Held {
    #[default]
    No,
    Forever,
    /// Until as many calls as the barrier counts are held together.
    Together(Arc<Barrier>),
}

impl Egress for Gate {
    async fn send(&self, request: &Request, _: String) -> Result<Answer, String> {
        self.sent.lock().unwrap().push(request.sequence);
        self.called.notify_one();
        match &self.held {
            Held::No => {}
            Held::Forever => pending::<()>().await,
            Held::Together(barrier) => {
                barrier.wait().await;
            }
        }
        tokio::task::yield_now().await;
        Ok(Answer {
            status: 200,
            body: "{}".to_owned(),
        })
    }
}

/// `conductor`'s answer of each version's component, which remembers each version it was asked for.
#[derive(Default)]
struct Source {
    components: HashMap<String, Vec<u8>>,
    asked: Mutex<Vec<String>>,
}

impl ComponentSource for Source {
    fn component(&self, version: &str) -> impl Future<Output = Result<Vec<u8>, PortError>> + Send {
        self.asked.lock().unwrap().push(version.to_owned());
        let answered = self.components.get(version).cloned();
        ready(answered.ok_or_else(|| PortError("conductor answered 404".to_owned())))
    }
}

/// The runtime of a project whose version's component's core `run` function has `body`, compiled
/// here and never kept, its runs within `time_millis`.
fn runtime(body: &str, time_millis: u64) -> ComponentRuntime<Source> {
    let limits = RunLimits {
        time_millis,
        memory_bytes: RUN_MEMORY_MAX_BYTES,
    };
    let key = Key::read(&[0; KEY_BYTES][..]).unwrap();
    let kept = Kept::new(PathBuf::from("unused"), key);
    let runtime = ComponentRuntime::new(Source::default(), kept, limits).unwrap();
    let compiled = Component::new(&runtime.engine, component(body)).unwrap();
    runtime.cell(SHA256).unwrap().set(compiled).unwrap();
    runtime
}

/// Runs `tool` from the component `tools` names in `runtime`, through `route` and `gate`.
async fn run_from(
    runtime: &ComponentRuntime<Source>,
    (tool, tools): (&str, Tools),
    route: &Route,
    gate: &Gate,
) -> Result<ToolRun, PortError> {
    let work = Work {
        run_id: RUN.to_owned(),
        tool: tool.to_owned(),
        input: "{}".to_owned(),
        tools,
    };
    let exits = Exits {
        calls: route.clone(),
        egress: gate.clone(),
    };
    runtime.run(&work, exits).await
}

/// Runs `tool` from the component of the version `runtime` holds, through `route` and `gate`.
async fn run_tool(
    runtime: &ComponentRuntime<Source>,
    tool: &str,
    route: &Route,
    gate: &Gate,
) -> Result<ToolRun, PortError> {
    let tools = Tools::Kept {
        version: VERSION.to_owned(),
        sha256: SHA256.to_owned(),
    };
    run_from(runtime, (tool, tools), route, gate).await
}

/// Runs `body` as a tool, through `gate`: what the run gave, and the calls asked of `conductor`.
async fn run(body: &str, gate: &Gate) -> (Result<ToolRun, PortError>, Vec<(u32, String)>) {
    run_through(body, &Route::default(), gate).await
}

/// Runs `body` as a tool, through `route` and `gate`: what the run gave, and the calls asked.
async fn run_through(
    body: &str,
    route: &Route,
    gate: &Gate,
) -> (Result<ToolRun, PortError>, Vec<(u32, String)>) {
    let ran = run_tool(&runtime(body, LIMIT_MILLIS), "curate", route, gate).await;
    let asked = route.asked.lock().unwrap().clone();
    (ran, asked)
}

/// What the tool of `run` returned; a run a call stopped returned nothing.
fn returned(run: ToolRun) -> Result<String, String> {
    match run.ended {
        Ended::Returned(returned) => returned,
        Ended::Stopped(stop) => panic!("the run stopped at a call: {stop:?}"),
    }
}

/// The calls `asked` names, by sequence and endpoint.
fn calls(asked: &[(u32, String)]) -> Vec<(u32, &str)> {
    asked.iter().map(|(at, to)| (*at, to.as_str())).collect()
}

/// Starts `tool` in `runtime` as a task of its own, as a project process starts each run.
fn start(
    runtime: &Arc<ComponentRuntime<Source>>,
    tool: &str,
    gate: &Gate,
) -> tokio::task::JoinHandle<Result<ToolRun, PortError>> {
    let (runtime, tool, gate) = (Arc::clone(runtime), tool.to_owned(), gate.clone());
    tokio::spawn(async move { run_tool(&runtime, &tool, &Route::default(), &gate).await })
}

/// What the tool of the run started as `task` returned, or why the run stopped.
async fn result(
    task: tokio::task::JoinHandle<Result<ToolRun, PortError>>,
) -> Result<Result<String, String>, PortError> {
    let ran = tokio::time::timeout(BOUND, task).await.unwrap().unwrap();
    ran.map(returned)
}

fn time_limit() -> Result<ToolRun, PortError> {
    Err(PortError(TIME_LIMIT_REACHED.to_owned()))
}

#[tokio::test]
async fn each_call_is_numbered_and_asked_and_only_a_sent_one_reaches_egress() {
    let body = format!(
        "{} {} {} {ANSWER}",
        call(130, 10),
        call(150, 11),
        call(100, 12)
    );
    let gate = Gate::default();
    let (ran, asked) = run(&body, &gate).await;
    assert_eq!(returned(ran.unwrap()), Ok("{}".to_owned()));
    assert_eq!(
        calls(&asked),
        [(1, "notes.list"), (2, "notes.admin"), (2, "notes.create")]
    );
    assert_eq!(*gate.sent.lock().unwrap(), [1, 2]);
}

/// A call its run made in an earlier attempt gets the answer saved for it, takes its number again
/// and never reaches `egress`; the call after it is sent.
#[tokio::test]
async fn a_replayed_call_gets_its_saved_answer_without_reaching_egress() {
    let saved = Answer {
        status: 200,
        body: "[]".to_owned(),
    };
    let route = Route::deciding("notes.list", Decision::Replay(saved));
    let body = format!("{} {} {ANSWER}", call(130, 10), call(100, 12));
    let gate = Gate::default();
    let (ran, asked) = run_through(&body, &route, &gate).await;
    assert_eq!(returned(ran.unwrap()), Ok("{}".to_owned()));
    assert_eq!(calls(&asked), [(1, "notes.list"), (2, "notes.create")]);
    assert_eq!(*gate.sent.lock().unwrap(), [2]);
}

/// A call that waits for its approval, one that differs from the step its run saved, and one sent
/// before with no answer known each stop the attempt at that call: the tool goes no further and
/// nothing reaches `egress`.
#[tokio::test]
async fn a_call_that_waits_diverges_or_is_uncertain_stops_the_attempt_there() {
    let refused = |reason: &str| Decision::Refused(reason.to_owned());
    for (decision, stop) in [
        (Decision::Wait, Stop::Waiting),
        (refused("diverged"), Stop::Diverged),
        (refused("uncertain"), Stop::Uncertain),
    ] {
        let route = Route::deciding("notes.create", decision);
        let body = format!("{} {} {ANSWER}", call(100, 12), call(130, 10));
        let gate = Gate::default();
        let (ran, asked) = run_through(&body, &route, &gate).await;
        assert_eq!(ran.unwrap().ended, Ended::Stopped(stop));
        assert_eq!(calls(&asked), [(1, "notes.create")], "{stop:?}");
        assert_eq!(*gate.sent.lock().unwrap(), Vec::<u32>::new(), "{stop:?}");
    }
}

/// Code isolation attack 8, for time: a tool that computes forever and never yields is stopped
/// by the epoch deadline at its time limit.
#[tokio::test]
async fn a_tool_that_never_yields_is_stopped_at_its_time_limit() {
    let (ran, asked) = run(
        "(loop $forever (br $forever)) unreachable",
        &Gate::default(),
    )
    .await;
    assert_eq!(ran, time_limit());
    assert_eq!(asked, []);
}

/// Code isolation attack 8, for time: a tool that loops on connector calls is stopped at its wall
/// time, its calls included.
#[tokio::test]
async fn a_tool_that_loops_on_connector_calls_is_stopped_at_its_wall_time() {
    let body = format!(
        "(loop $forever {} (br $forever)) unreachable",
        call(130, 10)
    );
    let gate = Gate::default();
    let (ran, asked) = run(&body, &gate).await;
    assert_eq!(ran, time_limit());
    assert!(asked.len() > 1, "{asked:?}");
}

/// Code isolation attack 8, for time: a tool waiting on a call that never answers is stopped at
/// its wall time.
#[tokio::test]
async fn a_tool_waiting_on_a_call_that_never_answers_is_stopped_at_its_wall_time() {
    let gate = Gate {
        held: Held::Forever,
        ..Gate::default()
    };
    let (ran, asked) = run(&format!("{} {ANSWER}", call(130, 10)), &gate).await;
    assert_eq!(ran, time_limit());
    assert_eq!(asked.len(), 1);
}

/// Code isolation attack 8, for memory: a tool that grows its memory past 256 MiB is stopped at
/// its memory limit; past it, it would answer, so only the limit stops it.
#[tokio::test]
async fn a_tool_that_allocates_past_its_memory_limit_is_stopped_there() {
    let pages = RUN_MEMORY_MAX_BYTES / 65_536;
    let body = format!(
        "(loop $grow (br_if $grow (i32.ne (memory.grow (i32.const 256)) (i32.const -1)))) \
         (if (result i32) (i32.gt_u (memory.size) (i32.const {pages})) (then {ANSWER}) \
           (else unreachable))"
    );
    let (ran, _) = run(&body, &Gate::default()).await;
    assert_eq!(ran, Err(PortError(MEMORY_LIMIT_REACHED.to_owned())));
}

#[tokio::test]
async fn a_tool_that_traps_fails_with_no_more_than_that() {
    let (ran, _) = run("unreachable", &Gate::default()).await;
    assert_eq!(
        ran,
        Err(PortError("the tool stopped with an error".to_owned()))
    );
}

/// By the length of the tool's name, its pointer and length being the core function's first two
/// parameters: `spin` (4) makes one call and then computes forever, `allocate` (8) grows its memory
/// past the limit, and any other answers.
fn by_tool() -> String {
    format!(
        "(if (i32.eq (local.get 1) (i32.const 4)) (then {} (loop $forever (br $forever)))) \
         (if (i32.eq (local.get 1) (i32.const 8)) (then \
           (loop $grow (br_if $grow (i32.ne (memory.grow (i32.const 256)) (i32.const -1)))) \
           unreachable)) \
         {ANSWER}",
        call(130, 10)
    )
}

/// Code isolation attack 8, beside other runs: in one project's runtime, on one thread, a run that
/// computes forever and one that exhausts its memory are each stopped at their own limit, while a
/// run started beside them answers before the one that computes is stopped.
#[tokio::test]
async fn a_run_stopped_at_its_limits_never_stops_or_slows_the_runs_beside_it() {
    let runtime = Arc::new(runtime(&by_tool(), BESIDE_LIMIT_MILLIS));
    let gate = Gate::default();
    let spinning = start(&runtime, "spin", &gate);
    let computing = tokio::time::timeout(BOUND, gate.called.notified()).await;
    assert!(computing.is_ok(), "the spinning run never made its call");
    let allocating = start(&runtime, "allocate", &gate);
    let answering = start(&runtime, "answer", &gate);
    assert_eq!(result(answering).await, Ok(Ok("{}".to_owned())));
    assert!(
        !spinning.is_finished(),
        "the run beside it answered only once the spinning one was stopped"
    );
    assert_eq!(
        result(allocating).await,
        Err(PortError(MEMORY_LIMIT_REACHED.to_owned()))
    );
    assert_eq!(
        result(spinning).await,
        Err(PortError(TIME_LIMIT_REACHED.to_owned()))
    );
}

/// Code isolation attacks 4 and 6, in part, for runs of one project: each run fails if it finds a
/// mark in its memory, then leaves one and holds its call until the run beside it has left its
/// own, so both hold their marks at once; a later run starts clean too.
#[tokio::test]
async fn no_run_sees_what_a_run_beside_it_or_before_it_left_in_its_memory() {
    let body = format!(
        "(if (i32.load8_u (i32.const 300)) (then unreachable)) \
         (i32.store8 (i32.const 300) (i32.const 1)) {} {ANSWER}",
        call(130, 10)
    );
    let runtime = Arc::new(runtime(&body, LIMIT_MILLIS));
    let gate = Gate {
        held: Held::Together(Arc::new(Barrier::new(2))),
        ..Gate::default()
    };
    let first = start(&runtime, "curate", &gate);
    let second = start(&runtime, "curate", &gate);
    assert_eq!(result(first).await, Ok(Ok("{}".to_owned())));
    assert_eq!(result(second).await, Ok(Ok("{}".to_owned())));
    let later = start(&runtime, "curate", &Gate::default());
    assert_eq!(result(later).await, Ok(Ok("{}".to_owned())));
}
