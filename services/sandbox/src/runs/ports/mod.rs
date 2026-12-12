//! What running work needs: where work comes from, where a tool runs, and the way out.

use std::future::Future;

use super::domain::{Answer, Finished, Request, ToolRun, Work};

/// Why a port could not do its part.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PortError(pub String);

/// `conductor`'s work API, for this sandbox's one project.
pub trait WorkSource: Send + Sync {
    /// The next run, handed out to this sandbox only; `None` when nothing is queued.
    fn next(&self) -> impl Future<Output = Result<Option<Work>, PortError>> + Send;

    fn report(
        &self,
        run_id: &str,
        finished: Finished,
    ) -> impl Future<Output = Result<(), PortError>> + Send;
}

/// `egress`, through which a run's one call leaves.
pub trait Egress: Clone + Send + Sync + 'static {
    fn send(
        &self,
        request: &Request,
        body: String,
    ) -> impl Future<Output = Result<Answer, String>> + Send;
}

/// Where a tool runs: a fresh, isolated instance per run, whose only way out is its run's call.
pub trait ToolRuntime: Send + Sync {
    fn run<E: Egress>(
        &self,
        work: &Work,
        egress: E,
    ) -> impl Future<Output = Result<ToolRun, PortError>> + Send;
}
