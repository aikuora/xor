//! The rules of the record, without I/O: what kinds of entry exist, which call a run may have
//! recorded, which revocation, if any, refuses it, and, in `models`, which model call may leave.

mod models;

pub use models::{
    MODEL_CALL_SECONDS, ModelCall, ModelRefusal, Observed, SessionStep, answer_content,
    judge_model_call,
};

use crate::governance::{Endpoint, Standing};
use crate::ids::RevocationId;

/// The sequence of a run's one call: a run makes one call until a request names its own.
pub const FIRST_SEQUENCE: i32 = 1;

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

/// A run may have only its own exact call recorded, and only while it is running: `running` is
/// its endpoint then, or `None` when it is not running.
pub fn may_record(running: Option<&Endpoint>, asked: &Endpoint) -> bool {
    running.is_some_and(|endpoint| endpoint == asked)
}

/// Whether a run's call may leave, given where its Grant and its connector's credential stand: only
/// with both, and when either was revoked, the revocation that refuses it.
pub fn allowed(grant: &Standing, credential: &Standing) -> Result<(), Option<RevocationId>> {
    match (grant, credential) {
        (Standing::Applies, Standing::Applies) => Ok(()),
        (Standing::Revoked(revocation), _) | (_, Standing::Revoked(revocation)) => {
            Err(Some(revocation.clone()))
        }
        _ => Err(None),
    }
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
    fn a_call_needs_its_grant_and_its_credential_and_names_what_revoked_either() {
        let grant = crate::ids::GrantId::parse("4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d").unwrap();
        let revocation = RevocationId::from(grant);
        let revoked = Standing::Revoked(revocation.clone());
        assert_eq!(allowed(&Standing::Applies, &Standing::Applies), Ok(()));
        assert_eq!(
            allowed(&revoked, &Standing::Applies),
            Err(Some(revocation.clone()))
        );
        assert_eq!(allowed(&Standing::Applies, &revoked), Err(Some(revocation)));
        assert_eq!(allowed(&Standing::Missing, &Standing::Applies), Err(None));
        assert_eq!(allowed(&Standing::Applies, &Standing::Missing), Err(None));
    }
}
