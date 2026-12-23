//! A build's rules, without I/O: a version is kept only when its manifest, read twice from the same
//! compiled component, answers the same both times and within its limit, and the component is
//! within the size a build may keep.

pub use protocol::{COMPONENT_MAX_BYTES, MANIFEST_MAX_BYTES};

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
    /// The manifest, as the component answered it both times, and that component, which is kept
    /// with the version and is the only one its runs load.
    Manifest {
        manifest: String,
        component: Vec<u8>,
    },
    /// Why the version is refused.
    Refused(String),
}

/// The verdict on `component` and two reads of its manifest: each read gives the manifest, or why
/// the component stopped.
pub fn verdict(component: Vec<u8>, [first, second]: [Result<String, String>; 2]) -> Outcome {
    if component.len() > COMPONENT_MAX_BYTES {
        return Outcome::Refused(format!(
            "the component is larger than {COMPONENT_MAX_BYTES} bytes"
        ));
    }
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
        (Ok(manifest), Ok(_)) => Outcome::Manifest {
            manifest,
            component,
        },
    }
}

/// A refusal because the bundle could not be compiled into a component.
pub fn not_compiled(reason: &str) -> Outcome {
    Outcome::Refused(format!("the bundle could not be compiled: {reason}"))
}

#[cfg(test)]
mod tests;
