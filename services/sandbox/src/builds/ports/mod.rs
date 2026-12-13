//! What a build needs: where builds come from, the compiler, and the reader of a component's
//! manifest.

use std::future::Future;

use super::domain::{Build, Outcome};

/// Why a port could not do its part.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PortError(pub String);

/// `conductor`'s builds, for this sandbox's one project.
pub trait BuildSource: Send + Sync {
    /// The next version to build; `None` when none waits.
    fn next(&self) -> impl Future<Output = Result<Option<Build>, PortError>> + Send;

    fn report(
        &self,
        version_id: &str,
        outcome: Outcome,
    ) -> impl Future<Output = Result<(), PortError>> + Send;
}

/// Compiles a bundle into a component, with no network, within the build's limits; fails with a
/// reason the builder can read.
pub trait Compiler: Send + Sync {
    fn compile(&self, build: &Build) -> impl Future<Output = Result<Vec<u8>, String>> + Send;
}

/// Reads a component's manifest with nothing granted, within the build's limits.
pub trait ManifestReader: Send + Sync {
    /// Calls the component's `manifest` export twice, each time in a fresh store and instance; each
    /// read gives the manifest or why the component stopped, and loading fails with a reason.
    fn read_twice(
        &self,
        component: Vec<u8>,
    ) -> impl Future<Output = Result<[Result<String, String>; 2], String>> + Send;
}
