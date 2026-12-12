//! Running one run: take it, run its tool, report how it ended.

use super::domain::{Finished, is_tool_name};
use super::ports::{Egress, PortError, ToolRuntime, WorkSource};

/// The ports running work needs, apart so the use case takes them as one.
pub struct Ports<W, T, E> {
    pub work: W,
    pub runtime: T,
    pub egress: E,
}

/// Runs the next run, if any; `true` when there was one.
///
/// A tool that cannot be loaded or run fails its run, so a run handed out is always reported.
pub async fn run_work<W: WorkSource, T: ToolRuntime, E: Egress>(
    ports: &Ports<W, T, E>,
) -> Result<bool, PortError> {
    let Some(work) = ports.work.next().await? else {
        return Ok(false);
    };
    let finished = if is_tool_name(&work.tool) {
        match ports.runtime.run(&work, ports.egress.clone()).await {
            Ok(run) => Finished::from(run),
            Err(failure) => failed(&failure.0),
        }
    } else {
        failed("no such tool")
    };
    ports.work.report(&work.run_id, finished).await?;
    Ok(true)
}

fn failed(output: &str) -> Finished {
    Finished {
        succeeded: false,
        output: output.to_owned(),
        startup_micros: 0,
    }
}

#[cfg(test)]
mod tests;
