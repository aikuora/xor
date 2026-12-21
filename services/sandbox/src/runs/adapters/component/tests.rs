//! Components written by hand in the WebAssembly text format, each with a `run` export that
//! behaves as one attack on a run's limits or calls: it computes forever, loops on connector calls,
//! waits on a call that never answers, exhausts memory, or asks for calls `conductor` refuses. The
//! time limit is a fraction of a second here, so no test waits for the production one.

use std::future::{Future, pending, ready};
use std::sync::{Arc, Mutex};

use super::super::super::domain::{Answer, Asked, Decision, RUN_MEMORY_MAX_BYTES, Request};
use super::*;

const RUN: &str = "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22";
/// The time limit of every run here, in milliseconds.
const LIMIT_MILLIS: u64 = 200;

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

/// `conductor`'s call route, which remembers each call asked and refuses `notes.admin`.
#[derive(Clone, Default)]
struct Route {
    asked: Arc<Mutex<Vec<(u32, String)>>>,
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
        let (connector, name) = endpoint.split_once('.').unwrap();
        ready(Ok(Decision::Send(Request {
            project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
            run_id: run_id.to_owned(),
            sequence: asked.sequence,
            connector: connector.to_owned(),
            endpoint: name.to_owned(),
            method: "POST".to_owned(),
            path: "/notes".to_owned(),
        })))
    }
}

/// `egress`, which remembers the sequence of each call sent, and answers it after letting other
/// tasks run, or never.
#[derive(Clone, Default)]
struct Gate {
    sent: Arc<Mutex<Vec<u32>>>,
    silent: bool,
}

impl Egress for Gate {
    async fn send(&self, request: &Request, _: String) -> Result<Answer, String> {
        self.sent.lock().unwrap().push(request.sequence);
        if self.silent {
            pending::<()>().await;
        }
        tokio::task::yield_now().await;
        Ok(Answer {
            status: 200,
            body: "{}".to_owned(),
        })
    }
}

/// Runs `body` as a tool, through `gate`: what the run gave, and the calls asked of `conductor`.
async fn run(body: &str, gate: &Gate) -> (Result<ToolRun, PortError>, Vec<(u32, String)>) {
    let limits = RunLimits {
        time_millis: LIMIT_MILLIS,
        memory_bytes: RUN_MEMORY_MAX_BYTES,
    };
    let runtime = ComponentRuntime::new(PathBuf::from("unused.wasm"), limits).unwrap();
    let compiled = Component::new(&runtime.engine, component(body)).unwrap();
    *runtime.compiled.lock().unwrap() = Some(compiled);
    let work = Work {
        run_id: RUN.to_owned(),
        tool: "curate".to_owned(),
        input: "{}".to_owned(),
    };
    let route = Route::default();
    let exits = Exits {
        calls: route.clone(),
        egress: gate.clone(),
    };
    let ran = runtime.run(&work, exits).await;
    let asked = route.asked.lock().unwrap().clone();
    (ran, asked)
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
    assert_eq!(ran.unwrap().result, Ok("{}".to_owned()));
    let asked: Vec<(u32, &str)> = asked.iter().map(|(at, to)| (*at, to.as_str())).collect();
    assert_eq!(
        asked,
        [(1, "notes.list"), (2, "notes.admin"), (2, "notes.create")]
    );
    assert_eq!(*gate.sent.lock().unwrap(), [1, 2]);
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
        silent: true,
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
