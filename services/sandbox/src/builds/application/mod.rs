//! Building one version: take it, compile its bundle, read its manifest twice, report the verdict
//! with the component it judged.

use super::domain::{Outcome, not_compiled, verdict};
use super::ports::{BuildSource, Compiler, ManifestReader, PortError};

/// The ports a build needs, apart so the use case takes them as one.
pub struct Ports<S, C, R> {
    pub builds: S,
    pub compiler: C,
    pub reader: R,
}

/// Builds the next version, if any; `true` when there was one.
///
/// Whatever stops the build refuses the version, so a build handed out is always reported.
pub async fn build_next<S: BuildSource, C: Compiler, R: ManifestReader>(
    ports: &Ports<S, C, R>,
) -> Result<bool, PortError> {
    let Some(build) = ports.builds.next().await? else {
        return Ok(false);
    };
    let outcome = match ports.compiler.compile(&build).await {
        Err(reason) => not_compiled(&reason),
        Ok(component) => match ports.reader.read_twice(component.clone()).await {
            Err(reason) => Outcome::Refused(format!("the component could not be loaded: {reason}")),
            Ok(reads) => verdict(component, reads),
        },
    };
    ports.builds.report(&build.version_id, outcome).await?;
    Ok(true)
}

#[cfg(test)]
mod tests;
