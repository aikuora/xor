//! Deploys' rules, without I/O: the project format a build reports, its limits, the changes a
//! version makes that wait for a project admin, and the states a version goes through.

mod changes;
mod check;
mod manifest;

pub use changes::{Change, changes};
pub use check::parse;
#[cfg(test)]
pub use manifest::{FORMAT, Manifest};

/// The largest bundle a version may upload, in bytes.
pub use protocol::BUNDLE_MAX_BYTES;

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

#[cfg(test)]
mod tests;
