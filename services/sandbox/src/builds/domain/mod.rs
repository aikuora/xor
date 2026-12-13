//! A build's rules, without I/O: a version is kept only when its manifest, read twice from the same
//! compiled component, answers the same both times and within its limit.

pub use protocol::MANIFEST_MAX_BYTES;

/// One version to build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    pub version_id: String,
    /// One ES module with every dependency inlined.
    pub bundle: String,
}

/// How a build ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The manifest, as the component answered it both times.
    Manifest(String),
    /// Why the version is refused.
    Refused(String),
}

/// The verdict on two reads of a component's manifest: each read gives the manifest, or why the
/// component stopped.
pub fn verdict(first: Result<String, String>, second: Result<String, String>) -> Outcome {
    match (first, second) {
        (Err(reason), _) | (Ok(_), Err(reason)) => {
            Outcome::Refused(format!("reading the manifest failed: {reason}"))
        }
        (Ok(first), Ok(second)) if first != second => {
            Outcome::Refused("the manifest answered differently on a second read".to_owned())
        }
        (Ok(manifest), Ok(_)) if manifest.len() > MANIFEST_MAX_BYTES => Outcome::Refused(format!(
            "the manifest is larger than {MANIFEST_MAX_BYTES} bytes"
        )),
        (Ok(manifest), Ok(_)) => Outcome::Manifest(manifest),
    }
}

/// A refusal because the bundle could not be compiled into a component.
pub fn not_compiled(reason: &str) -> Outcome {
    Outcome::Refused(format!("the bundle could not be compiled: {reason}"))
}

#[cfg(test)]
mod tests;
