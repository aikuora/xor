//! A run's work, the one call it may make, and how it ended.

/// The request for the run's one exact call, as `conductor` issued it; it travels unchanged.
pub use protocol::Request;

/// Whether the tool's call is the one `request` allows: same method, same path.
pub fn allows(request: &Request, method: &str, path: &str) -> bool {
    request.method == method && request.path == path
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

/// Whether `tool` can name a component file: lowercase letters, digits and `_` only, so it never
/// reaches outside the tools' folder.
pub fn is_tool_name(tool: &str) -> bool {
    !tool.is_empty()
        && tool
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests;
