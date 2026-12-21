//! The rules of the record, without I/O: what kinds of entry exist, which revocation, if any,
//! refuses a run's call, and, in `models`, which model call may leave. Which of a run's calls may
//! be recorded is runs' rule, which the record applies again.

mod models;
mod steps;

pub use models::{
    MODEL_CALL_SECONDS, ModelCall, ModelRefusal, Observed, SessionStep, answer_content,
    judge_model_call,
};
pub use steps::{KeptOutcome, KeptStep};

use crate::governance::Standing;
use crate::ids::RevocationId;

/// What an entry records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    ApprovalApproved,
    ExternalCall,
    RunFinished,
    /// A person a trusted provider vouched for was refused a session in console.
    SignInRefused,
    /// A person redeemed an invitation and became a project admin.
    InvitationRedeemed,
    /// A project admin approved a version's changes.
    ChangesApproved,
    /// A project admin entered a connector's credential.
    CredentialEntered,
    /// A project admin revoked a Grant.
    GrantRevoked,
    /// A project admin revoked a connector's credential.
    CredentialRevoked,
    /// A running run's call was refused, because a revocation ended what it needed.
    CallRefused,
    /// A recorded call outlived the time a call may take while its run had not ended, so whether
    /// it reached its host is not known.
    CallUncertain,
    /// A model call about to leave.
    ModelCall,
    /// A model call's answer, with its usage.
    ModelCallAnswered,
    /// A model call's failure, as its provider or `egress` named it.
    ModelCallFailed,
    /// A recorded model call outlived the time `egress` may take on it without an outcome, so
    /// whether its provider answered or charged it is not known; it is metered with no tokens.
    ModelCallUncertain,
    /// A model call the record refused, naming why.
    ModelCallRefused,
}

/// Each kind of entry, with the name the record keeps it by.
const NAMES: [(EntryKind, &str); 16] = [
    (EntryKind::ApprovalApproved, "approval.approved"),
    (EntryKind::ExternalCall, "external_call"),
    (EntryKind::RunFinished, "run.finished"),
    (EntryKind::SignInRefused, "sign_in.refused"),
    (EntryKind::InvitationRedeemed, "invitation.redeemed"),
    (EntryKind::ChangesApproved, "changes.approved"),
    (EntryKind::CredentialEntered, "credential.entered"),
    (EntryKind::GrantRevoked, "grant.revoked"),
    (EntryKind::CredentialRevoked, "credential.revoked"),
    (EntryKind::CallRefused, "call.refused"),
    (EntryKind::CallUncertain, "external_call.uncertain"),
    (EntryKind::ModelCall, "model_call"),
    (EntryKind::ModelCallAnswered, "model_call.answered"),
    (EntryKind::ModelCallFailed, "model_call.failed"),
    (EntryKind::ModelCallUncertain, "model_call.uncertain"),
    (EntryKind::ModelCallRefused, "model_call.refused"),
];

impl EntryKind {
    pub fn as_str(self) -> &'static str {
        NAMES
            .iter()
            .find(|(kind, _)| *kind == self)
            .map_or("", |(_, name)| name)
    }
}

/// The revocation that refuses a run's call, given where its Grant and its connector's credential
/// stand, if either was revoked.
pub fn revocation(grant: &Standing, credential: &Standing) -> Option<RevocationId> {
    match (grant, credential) {
        (Standing::Revoked(revocation), _) | (_, Standing::Revoked(revocation)) => {
            Some(revocation.clone())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_have_their_names() {
        assert_eq!(EntryKind::ExternalCall.as_str(), "external_call");
        assert_eq!(EntryKind::RunFinished.as_str(), "run.finished");
        assert_eq!(EntryKind::ApprovalApproved.as_str(), "approval.approved");
        assert_eq!(EntryKind::SignInRefused.as_str(), "sign_in.refused");
        assert_eq!(EntryKind::CallRefused.as_str(), "call.refused");
        assert_eq!(EntryKind::CallUncertain.as_str(), "external_call.uncertain");
        assert_eq!(EntryKind::ModelCall.as_str(), "model_call");
        assert_eq!(
            EntryKind::ModelCallUncertain.as_str(),
            "model_call.uncertain"
        );
        for (kind, name) in NAMES {
            assert_eq!(kind.as_str(), name);
        }
    }

    #[test]
    fn a_refused_call_names_what_revoked_its_grant_or_its_credential() {
        let grant = crate::ids::GrantId::parse("4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d").unwrap();
        let revoked = RevocationId::from(grant);
        let standing = Standing::Revoked(revoked.clone());
        assert_eq!(revocation(&Standing::Applies, &Standing::Applies), None);
        assert_eq!(
            revocation(&standing, &Standing::Applies),
            Some(revoked.clone())
        );
        assert_eq!(revocation(&Standing::Missing, &standing), Some(revoked));
        assert_eq!(revocation(&Standing::Missing, &Standing::Applies), None);
    }
}
