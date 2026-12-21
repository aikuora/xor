//! Running one run: take it, run its tool, report how it ended.

use super::domain::Finished;
use super::ports::{CallRoute, Egress, Exits, PortError, ToolRuntime, WorkSource};

/// The ports running work needs, apart so the use case takes them as one.
pub struct Ports<W, T, C, E> {
    pub work: W,
    pub runtime: T,
    pub exits: Exits<C, E>,
}

/// Runs the next run, if any; `true` when there was one.
///
/// A tool that cannot be loaded, fails, or is stopped at its limits fails its run, so a run handed
/// out is always reported.
pub async fn run_work<W: WorkSource, T: ToolRuntime, C: CallRoute, E: Egress>(
    ports: &Ports<W, T, C, E>,
) -> Result<bool, PortError> {
    let Some(work) = ports.work.next().await? else {
        return Ok(false);
    };
    let finished = match ports.runtime.run(&work, ports.exits.clone()).await {
        Ok(run) => Finished::from(run),
        Err(failure) => failed(&failure.0),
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
