//! A run's work, the one call it may make, and how it ended.

/// The request for the run's one exact call, as `conductor` issued it; it travels unchanged.
pub use protocol::Request;
use serde_json::{Map, Value};

/// Whether the tool's call is the one `request` allows: the same endpoint, named
/// `<connector>.<endpoint>`.
pub fn allows(request: &Request, endpoint: &str) -> bool {
    endpoint.split_once('.') == Some((request.connector.as_str(), request.endpoint.as_str()))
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
    pub request: Request,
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
