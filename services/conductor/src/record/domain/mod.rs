//! The rules of the record, without I/O: what kinds of entry exist, and which call a run may
//! have recorded.

use crate::governance::Endpoint;

/// What an entry records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    ApprovalApproved,
    ExternalCall,
    RunFinished,
    /// A person a trusted provider vouched for was refused a session in console.
    SignInRefused,
}

impl EntryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApprovalApproved => "approval.approved",
            Self::ExternalCall => "external_call",
            Self::RunFinished => "run.finished",
            Self::SignInRefused => "sign_in.refused",
        }
    }
}

/// A run may have only its own exact call recorded, and only while it is running: `running` is
/// its endpoint then, or `None` when it is not running.
pub fn may_record(running: Option<&Endpoint>, asked: &Endpoint) -> bool {
    running.is_some_and(|endpoint| endpoint == asked)
}

#[cfg(test)]
mod tests {
    use crate::governance::Method;

    use super::*;

    fn endpoint(path: &str) -> Endpoint {
        Endpoint {
            connector: "notes".to_owned(),
            name: "create".to_owned(),
            method: Method::Post,
            path: path.to_owned(),
        }
    }

    #[test]
    fn only_the_running_runs_own_call_is_recorded() {
        assert!(may_record(Some(&endpoint("/notes")), &endpoint("/notes")));
        assert!(!may_record(Some(&endpoint("/notes")), &endpoint("/admin")));
        assert!(!may_record(None, &endpoint("/notes")));
    }

    #[test]
    fn kinds_have_their_names() {
        assert_eq!(EntryKind::ExternalCall.as_str(), "external_call");
        assert_eq!(EntryKind::RunFinished.as_str(), "run.finished");
        assert_eq!(EntryKind::ApprovalApproved.as_str(), "approval.approved");
        assert_eq!(EntryKind::SignInRefused.as_str(), "sign_in.refused");
    }
}
