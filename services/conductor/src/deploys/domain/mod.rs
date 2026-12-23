//! Deploys' rules, without I/O: the project format a build reports, its limits, the uses of
//! endpoints a project admin approves, the changes a version makes to what was approved, which
//! wait for a project admin, the model providers that need a key, and the states a version goes
//! through.

mod agents;
mod approvals;
mod changes;
mod check;
mod manifest;

pub use agents::{is_model_id, running};
pub use approvals::{uses, waiting};
pub use changes::Change;
#[cfg(test)]
pub use changes::changes;
pub use check::{is_name, parse};
#[cfg(test)]
pub use manifest::FORMAT;
pub use manifest::Manifest;
pub use manifest::{Agent, Model, Provider, ProviderKind, Reasoning, Tool};

/// The largest bundle a version may upload, in bytes.
pub use protocol::BUNDLE_MAX_BYTES;

/// Whether a declared model provider's key is entered, for its name and kind both. A provider waits
/// for no approval: entering its key is the project admin's consent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Entered,
    Needed,
}

impl KeyState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Entered => "entered",
            Self::Needed => "needed",
        }
    }
}

/// A model provider a version declares, with whether its key is entered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelProvider {
    pub name: String,
    pub kind: ProviderKind,
    pub key: KeyState,
}

/// Where a version is: its build runs, it was kept, or it was refused with a reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionState {
    Building,
    Active,
    Refused,
}

impl VersionState {
    pub const ALL: [Self; 3] = [Self::Building, Self::Active, Self::Refused];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Building => "building",
            Self::Active => "active",
            Self::Refused => "refused",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == text)
    }
}

/// Why a build was refused, as the record keeps it: the build refused the bundle, or the manifest
/// it read does not follow the project format. The reason itself stays with the version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildRefusal {
    Build,
    Manifest,
}

impl BuildRefusal {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Build => "build",
            Self::Manifest => "manifest",
        }
    }
}

#[cfg(test)]
mod tests;
