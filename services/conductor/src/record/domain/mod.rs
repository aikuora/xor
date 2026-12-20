//! The rules of the record, without I/O: what kinds of entry exist, which call a run may have
//! recorded, and which revocation, if any, refuses it.

use crate::governance::{Endpoint, Standing};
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
}

/// Each kind of entry, with the name the record keeps it by.
const NAMES: [(EntryKind, &str); 11] = [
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
