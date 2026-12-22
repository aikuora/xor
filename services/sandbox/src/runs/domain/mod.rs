//! A run's work, its limits, each call it asks to make, and how it ended.

mod admission;

pub use admission::{Admission, NoRunFits, Parallelism};
/// The request for one of the run's calls, as `conductor` issued it; it travels unchanged.
pub use protocol::Request;
use serde_json::{Map, Value};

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
    /// It may not, for this reason.
    Refused(String),
}

/// Whether `request` is the one `conductor` issues for `asked` of `run_id`: the same run, sequence
/// and endpoint, named `<connector>.<endpoint>`.
pub fn issued_for(request: &Request, run_id: &str, asked: &Asked) -> bool {
    request.run_id == run_id
        && request.sequence == asked.sequence
        && asked.endpoint.split_once('.')
            == Some((request.connector.as_str(), request.endpoint.as_str()))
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
}

/// The external system's answer, as the tool sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: String,
}

/// What running a tool gave: its output or its failure, and how long it took to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRun {
    pub result: Result<String, String>,
    /// From asking for the tool to entering its export: compiling it or taking it from the cache,
    /// and instantiating it.
    pub startup_micros: u64,
}

/// The largest output a run reports, in characters; `protocol::RunResult` declares the same limit,
/// which a test checks.
pub const OUTPUT_MAX_CHARS: usize = 65_536;

/// How a run ended, as `conductor` stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    pub succeeded: bool,
    pub output: String,
    pub startup_micros: u64,
}

impl From<ToolRun> for Finished {
    fn from(run: ToolRun) -> Self {
        let (succeeded, output) = match run.result {
            Ok(output) if output.chars().count() > OUTPUT_MAX_CHARS => {
                (false, "the tool's output is too large".to_owned())
            }
            Ok(output) => (true, output),
            Err(failure) => (false, failure.chars().take(OUTPUT_MAX_CHARS).collect()),
        };
        Self {
            succeeded,
            output,
            startup_micros: run.startup_micros,
        }
    }
}

#[cfg(test)]
mod tests;
