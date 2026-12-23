//! What running work needs: where work comes from, where a version's component is read from, where
//! a tool runs, what decides each call it asks to make, and the way out.

use std::future::Future;

use super::domain::{Answer, Asked, Decision, Finished, Request, ToolRun, Work};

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

/// `conductor`'s call route, asked before each call a run makes.
pub trait CallRoute: Clone + Send + Sync + 'static {
    /// What `conductor` decided about the call `asked` of the run `run_id`; fails with why it
    /// could not be asked.
    fn ask(
        &self,
        run_id: &str,
        asked: &Asked,
    ) -> impl Future<Output = Result<Decision, String>> + Send;
}

/// `egress`, through which each call a run may make leaves.
pub trait Egress: Clone + Send + Sync + 'static {
    fn send(
        &self,
        request: &Request,
        body: String,
    ) -> impl Future<Output = Result<Answer, String>> + Send;
}

/// The ways a run's calls go: asked of `conductor`, then sent through `egress`.
#[derive(Clone)]
pub struct Exits<C, E> {
    pub calls: C,
    pub egress: E,
}

/// `conductor`'s answer of an active version's component, which a run reads when no kept file of
/// it loads.
pub trait ComponentSource: Send + Sync {
    /// The bytes of the component the build of `version`, a checked id, kept.
    fn component(&self, version: &str) -> impl Future<Output = Result<Vec<u8>, PortError>> + Send;
}

/// Where a tool runs: a fresh, isolated instance per run, within its limits, whose only way out is
/// the calls `conductor` lets it make.
pub trait ToolRuntime: Send + Sync {
    fn run<C: CallRoute, E: Egress>(
        &self,
        work: &Work,
        exits: Exits<C, E>,
    ) -> impl Future<Output = Result<ToolRun, PortError>> + Send;
}
