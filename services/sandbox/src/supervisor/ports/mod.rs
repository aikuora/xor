//! What the supervisor needs: which projects have work, and the processes it starts.

use std::collections::BTreeSet;
use std::future::Future;

/// Why a port could not do its part.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PortError(pub String);

/// `conductor`'s answer on which projects have work.
pub trait WorkIndex: Send + Sync {
    fn projects_with_work(&self) -> impl Future<Output = Result<Vec<String>, PortError>> + Send;
}

/// The project processes this supervisor started.
pub trait Workers: Send {
    /// The projects whose process still runs; those that exited are forgotten.
    fn running(&mut self) -> BTreeSet<String>;

    /// Starts the process of `project`, handing it its project's key.
    fn start(&mut self, project: &str) -> impl Future<Output = Result<(), PortError>> + Send;
}
