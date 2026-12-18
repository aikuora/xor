//! The id of a project, a UUID in its textual form, checked where it enters, so the rest of vault
//! never handles a malformed one.

use protocol::is_uuid;

/// A UUID of any case in lowercase, the one form vault keeps and compares ids in; `None` for
/// anything else.
pub fn lowercase_uuid(text: &str) -> Option<String> {
    is_uuid(text).then(|| text.to_ascii_lowercase())
}

/// A project: one tenant.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectId(String);

impl ProjectId {
    /// Accepts the 8-4-4-4-12 hexadecimal form, in any case, and keeps it in lowercase, the form the
    /// sealed format's `info` names it in.
    pub fn parse(text: &str) -> Option<Self> {
        lowercase_uuid(text).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_id_is_a_uuid_kept_in_lowercase() {
        let id = ProjectId::parse("0B0E7F4E-7C55-4C4E-9D55-6B1D2F0C9A01").unwrap();
        assert_eq!(id.as_str(), "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01");
        for text in ["", "notes", "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a0g", "../x"] {
            assert!(ProjectId::parse(text).is_none(), "{text:?}");
        }
    }
}
