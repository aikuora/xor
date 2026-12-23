//! A run's work and the component its tool runs from, its limits, each call it asks to make, and
//! how each attempt at it ended: returned, failed, waiting for a call's approval, or diverged from
//! the calls its run made before.

mod admission;

pub use admission::{Admission, NoRunFits, Parallelism};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use protocol::{RequestClaims, is_sha256, is_uuid};
use serde_json::{Map, Value};

/// The request `conductor` signed for one of the run's calls, which travels to `egress` unchanged.
pub type Request = String;

/// The wall time a run may take, its connector calls included, in milliseconds.
pub const RUN_TIME_LIMIT_MILLIS: u64 = 30_000;
/// The most memory a run may hold, every memory of its component together.
pub const RUN_MEMORY_MAX_BYTES: usize = 256 * 1024 * 1024;
/// What a run stopped at its time limit fails with.
pub const TIME_LIMIT_REACHED: &str = "the tool ran past its time limit";
/// What a run stopped at its memory limit fails with.
pub const MEMORY_LIMIT_REACHED: &str = "the tool ran past its memory limit";

/// How far a run may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunLimits {
    pub time_millis: u64,
    pub memory_bytes: usize,
}

/// The limits of every run.
pub const RUN_LIMITS: RunLimits = RunLimits {
    time_millis: RUN_TIME_LIMIT_MILLIS,
    memory_bytes: RUN_MEMORY_MAX_BYTES,
};

/// A call a run's tool asks to make: its sequence within the run, the endpoint as
/// `<connector>.<endpoint>`, and the body it would send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub sequence: u32,
    pub endpoint: String,
    pub body: String,
}

/// What `conductor` decided about an asked call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// It may leave, with this request.
    Send(Request),
    /// Its run made it in an earlier attempt, which got this answer; it does not leave again.
    Replay(Answer),
    /// It writes and waits for its approval, so the attempt ends here.
    Wait,
    /// It may not, for this reason.
    Refused(String),
}

/// Why the run's attempt stopped at a call, before its tool returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The call writes and waits for its approval; the run is run again from its start once it
    /// came.
    Waiting,
    /// The run, run again, asked for a call that differs from the one it made before.
    Diverged,
    /// The run, run again, reached a call that was sent before with no answer known, which never
    /// leaves again.
    Uncertain,
}

impl Stop {
    /// The stop a refusal `reason` of `conductor` makes: a call that diverged or is uncertain stops
    /// the run, where any other refusal is the tool's to handle.
    pub fn refused(reason: &str) -> Option<Self> {
        match reason {
            "diverged" => Some(Self::Diverged),
            "uncertain" => Some(Self::Uncertain),
            _ => None,
        }
    }
}

/// What a run that diverged ends with.
pub const DIVERGED: &str =
    "the tool, run again, asked for a call that differs from the one its run made before";
/// What a run fails with when it reaches a call sent before whose answer is not known.
pub const UNCERTAIN: &str =
    "the tool, run again, reached a call that was sent before and whose answer is not known";

/// Whether `request` is the one `conductor` issues for `asked` of `run_id`: its claims name the
/// same run, sequence and endpoint, named `<connector>.<endpoint>`. sandbox reads the claims only
/// for that, never checking the signature, which `egress` and `conductor` check; a request whose
/// claims it cannot read is issued for no call.
pub fn issued_for(request: &str, run_id: &str, asked: &Asked) -> bool {
    let Some(claims) = claims_of(request) else {
        return false;
    };
    claims.call().is_some_and(|call| {
        call.run_id == run_id
            && call.sequence == asked.sequence
            && asked.endpoint.split_once('.')
                == Some((call.connector.as_str(), call.endpoint.as_str()))
    })
}

/// The claims of a compact JWS, its second part, read without checking its signature.
fn claims_of(request: &str) -> Option<RequestClaims> {
    let mut parts = request.split('.');
    let (_, claims) = (parts.next()?, parts.next()?);
    let claims = URL_SAFE_NO_PAD.decode(claims).ok()?;
    serde_json::from_slice(&claims).ok()
}

/// The body a tool's call sends, from its request: `{"path"?, "query"?, "body"?}` as JSON text,
/// the call's facts by where each travels. The body goes as JSON text, or empty when there is none.
/// Facts in the path or the query are refused, since the run's path is fixed and nothing rebuilds a
/// call from its facts yet.
pub fn body_of(request: &str) -> Result<String, String> {
    let Ok(Value::Object(request)) = serde_json::from_str::<Value>(request) else {
        return Err("the call's request is not a JSON object".to_owned());
    };
    let mut body = None;
    for (travel, facts) in request {
        match travel.as_str() {
            "body" => body = Some(facts),
            "path" | "query" if facts.as_object().is_some_and(Map::is_empty) => {}
            "path" | "query" => {
                return Err("facts in the path or the query cannot be sent yet".to_owned());
            }
            _ => return Err(format!("the call's request has no place named {travel}")),
        }
    }
    Ok(body.map_or_else(String::new, |body| body.to_string()))
}

/// One run to execute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Work {
    pub run_id: String,
    pub tool: String,
    /// The tool's input, as JSON text.
    pub input: String,
    /// The component the tool runs from.
    pub tools: Tools,
}

/// The component a run's tool runs from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tools {
    /// The component the build of `version` kept, whose SHA-256 is `sha256`: the only one this
    /// run loads, however many versions follow.
    Kept { version: String, sha256: String },
    /// None that may load: the project has no version, the version's build kept no component, or
    /// the work named one in a form that is not a version id and a SHA-256.
    Missing,
}

/// Why a run whose version kept no component, or named it malformed, fails.
pub const NO_COMPONENT: &str =
    "the run's version keeps no component its tool can run from; deploy the project again";
/// Why a run fails when the component read for its version is not the one the version keeps.
pub const OTHER_COMPONENT: &str =
    "the component read for the run's version is not the one its build kept";

impl Tools {
    /// The component a work names by its version and that version's component's SHA-256, each in
    /// its own form.
    pub fn named(version: Option<String>, sha256: Option<String>) -> Self {
        match (version, sha256) {
            (Some(version), Some(sha256)) if is_uuid(&version) && is_sha256(&sha256) => {
                Self::Kept {
                    version: version.to_ascii_lowercase(),
                    sha256,
                }
            }
            _ => Self::Missing,
        }
    }
}

/// The external system's answer, as the tool sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: String,
}

/// What running a tool gave, and how long it took to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRun {
    pub ended: Ended,
    /// From asking for the tool to entering its export: compiling it or taking it from the cache,
    /// and instantiating it.
    pub startup_micros: u64,
}

/// How a tool's run ended: its tool returned its output or its failure, or a call stopped it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Returned(Result<String, String>),
    Stopped(Stop),
}

/// The largest output a run reports, in characters; `protocol::RunResult` declares the same limit,
/// which a test checks.
pub const OUTPUT_MAX_CHARS: usize = 65_536;

/// How a run's attempt ended, as `conductor` stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Succeeded,
    Failed,
    Waiting,
    Diverged,
}

impl Outcome {
    /// Its name in the work contract.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Waiting => "waiting",
            Self::Diverged => "diverged",
        }
    }
}

/// How a run's attempt ended, its output, and its time: to start, and from taking the run to its
/// end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    pub outcome: Outcome,
    pub output: String,
    pub startup_micros: u64,
    pub run_micros: u64,
}

impl Finished {
    /// The end of `run`, which took `run_micros` from taking it.
    pub fn of(run: ToolRun, run_micros: u64) -> Self {
        let (outcome, output) = match run.ended {
            Ended::Returned(Ok(output)) if output.chars().count() > OUTPUT_MAX_CHARS => {
                (Outcome::Failed, protocol::OUTPUT_TOO_LARGE.to_owned())
            }
            Ended::Returned(Ok(output)) => (Outcome::Succeeded, output),
            Ended::Returned(Err(failure)) => (Outcome::Failed, bounded(&failure)),
            Ended::Stopped(Stop::Waiting) => (Outcome::Waiting, String::new()),
            Ended::Stopped(Stop::Diverged) => (Outcome::Diverged, DIVERGED.to_owned()),
            Ended::Stopped(Stop::Uncertain) => (Outcome::Failed, UNCERTAIN.to_owned()),
        };
        Self {
            outcome,
            output,
            startup_micros: run.startup_micros,
            run_micros,
        }
    }

    /// A run that failed with `output` before its tool ran, after `run_micros`.
    pub fn failed(output: &str, run_micros: u64) -> Self {
        Self {
            outcome: Outcome::Failed,
            output: bounded(output),
            startup_micros: 0,
            run_micros,
        }
    }
}

fn bounded(output: &str) -> String {
    output.chars().take(OUTPUT_MAX_CHARS).collect()
}

#[cfg(test)]
mod tests;

/// Requests signed as `conductor` signs them, under a key made for the tests.
#[cfg(test)]
pub mod testing {
    use std::sync::OnceLock;

    use protocol::{CallClaims, RequestKeys, RequestPurpose};

    use super::{Request, claims_of};

    /// The project of every test's request.
    pub const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";

    /// The request `conductor` signs now for the call `sequence` of `run_id` to `endpoint` of
    /// `connector`.
    pub fn signed(run_id: &str, sequence: u32, (connector, endpoint): (&str, &str)) -> Request {
        static KEYS: OnceLock<RequestKeys> = OnceLock::new();
        let keys = KEYS
            .get_or_init(|| RequestKeys::read(&protocol::testing::key_line().unwrap()).unwrap());
        let call = CallClaims {
            run_id: run_id.to_owned(),
            step_id: "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b".to_owned(),
            sequence,
            connector: connector.to_owned(),
            endpoint: endpoint.to_owned(),
            method: "POST".to_owned(),
            path: "/notes".to_owned(),
            declaration: None,
            facts: String::new(),
        };
        keys.issue(
            PROJECT,
            RequestPurpose::Connector(call),
            protocol::unix_now(),
        )
        .unwrap()
    }

    /// The sequence `request`'s claims name.
    pub fn sequence_of(request: &str) -> u32 {
        claims_of(request)
            .and_then(|claims| claims.call().map(|call| call.sequence))
            .unwrap()
    }
}
