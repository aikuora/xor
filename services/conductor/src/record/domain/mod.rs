//! The rules of the record, without I/O: what kinds of entry exist, which revocation, if any,
//! refuses a run's call, and, in `models`, which model call may leave. Which of a run's calls may
//! be recorded is runs' rule, which the record applies again.

mod logged;
mod models;
mod steps;

pub use logged::{Declared, Logged, Named};
pub use models::{
    ModelCall, ModelCallTime, ModelRefusal, Observed, SessionStep, answer_content, judge_model_call,
};
pub use steps::{KeptOutcome, KeptStep};

use crate::governance::Standing;
use crate::ids::RevocationId;

/// How many refusals of one person are recorded per period; any more within it get the same
/// answer and leave no entry, so no one floods the record and no answer says the cap was reached.
pub const REFUSALS_MAX: u32 = 5;
/// The period over which a person's refusals are counted, in seconds.
pub const REFUSAL_PERIOD_SECONDS: u32 = 3600;

/// What an entry records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// The person who asked approved a step's exact effect with a node of its tree.
    ApprovalApproved,
    /// The person who asked rejected a step's exact effect with a node of its tree.
    ApprovalRejected,
    /// An approval outlived its lifetime unanswered.
    ApprovalExpired,
    /// A person's read or answer of an approval was refused.
    ApprovalRefused,
    /// A person's tool call, or their read of one, was refused.
    ToolCallRefused,
    /// A person's request to a session's route was refused.
    SessionRefused,
    ExternalCall,
    /// A run's call was refused at the call route or the record route, for a reason no
    /// revocation caused, with the person the run acts for.
    ExternalCallRefused,
    /// A run's first attempt started, which counts its tool call.
    RunStarted,
    /// A run's attempt ended at a call that waits for its approval; the run goes on in a later
    /// attempt.
    RunWaiting,
    /// A run ended, as its last attempt ended it or a revocation failed it before it ran again.
    RunFinished,
    /// A person a trusted provider vouched for was refused a sign-in to govern the project.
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
    /// A recorded call's answer, with the credential struck, saved as its step's.
    CallAnswered,
    /// A recorded call got no answer within the time a call may take, or outlived it while its run
    /// had not ended, so whether it reached its host is not known.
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
    /// A project admin added an app of a trusted provider.
    AppAdded,
    /// A project admin removed an app.
    AppRemoved,
    /// An operator made a project.
    ProjectCreated,
    /// An operator was given a credential to deploy a project.
    DeployCredentialIssued,
    /// A version was uploaded, and starts building.
    VersionDeployed,
    /// A version's build ended, and the version is active.
    VersionBuilt,
    /// A version's build ended, and the version was refused.
    VersionRefused,
    /// The approval of a step's exact effect opened, and waits for the person who asked.
    ApprovalPending,
    /// A project admin turned the project's review setting on or off.
    ReviewChanged,
    /// A first project admin approved a version's changes, which wait for another's approval.
    ChangesReviewed,
    /// A project admin's approval of a version's changes was refused by the review setting.
    ChangesRefused,
    /// A project admin's change of the review setting was refused.
    ReviewRefused,
}

/// Each kind of entry, with the name the record keeps it by.
const NAMES: [(EntryKind, &str); 37] = [
    (EntryKind::ApprovalApproved, "approval.approved"),
    (EntryKind::ApprovalRejected, "approval.rejected"),
    (EntryKind::ApprovalExpired, "approval.expired"),
    (EntryKind::ApprovalRefused, "approval.refused"),
    (EntryKind::ToolCallRefused, "tool_call.refused"),
    (EntryKind::SessionRefused, "session.refused"),
    (EntryKind::ExternalCall, "external_call"),
    (EntryKind::ExternalCallRefused, "external_call.refused"),
    (EntryKind::RunStarted, "run.started"),
    (EntryKind::RunWaiting, "run.waiting"),
    (EntryKind::RunFinished, "run.finished"),
    (EntryKind::SignInRefused, "sign_in.refused"),
    (EntryKind::InvitationRedeemed, "invitation.redeemed"),
    (EntryKind::ChangesApproved, "changes.approved"),
    (EntryKind::CredentialEntered, "credential.entered"),
    (EntryKind::GrantRevoked, "grant.revoked"),
    (EntryKind::CredentialRevoked, "credential.revoked"),
    (EntryKind::CallRefused, "call.refused"),
    (EntryKind::CallAnswered, "external_call.answered"),
    (EntryKind::CallUncertain, "external_call.uncertain"),
    (EntryKind::ModelCall, "model_call"),
    (EntryKind::ModelCallAnswered, "model_call.answered"),
    (EntryKind::ModelCallFailed, "model_call.failed"),
    (EntryKind::ModelCallUncertain, "model_call.uncertain"),
    (EntryKind::ModelCallRefused, "model_call.refused"),
    (EntryKind::AppAdded, "app.added"),
    (EntryKind::AppRemoved, "app.removed"),
    (EntryKind::ProjectCreated, "project.created"),
    (
        EntryKind::DeployCredentialIssued,
        "deploy_credential.issued",
    ),
    (EntryKind::VersionDeployed, "version.deployed"),
    (EntryKind::VersionBuilt, "version.built"),
    (EntryKind::VersionRefused, "version.refused"),
    (EntryKind::ApprovalPending, "approval.pending"),
    (EntryKind::ReviewChanged, "review.changed"),
    (EntryKind::ChangesReviewed, "changes.reviewed"),
    (EntryKind::ChangesRefused, "changes.refused"),
    (EntryKind::ReviewRefused, "review.refused"),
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
        assert_eq!(EntryKind::ApprovalRejected.as_str(), "approval.rejected");
        assert_eq!(EntryKind::ToolCallRefused.as_str(), "tool_call.refused");
        assert_eq!(EntryKind::SignInRefused.as_str(), "sign_in.refused");
        assert_eq!(EntryKind::CallRefused.as_str(), "call.refused");
        assert_eq!(
            EntryKind::ExternalCallRefused.as_str(),
            "external_call.refused"
        );
        assert_eq!(EntryKind::CallUncertain.as_str(), "external_call.uncertain");
        assert_eq!(EntryKind::CallAnswered.as_str(), "external_call.answered");
        assert_eq!(EntryKind::ModelCall.as_str(), "model_call");
        assert_eq!(
            EntryKind::ModelCallUncertain.as_str(),
            "model_call.uncertain"
        );
        assert_eq!(EntryKind::ProjectCreated.as_str(), "project.created");
        assert_eq!(
            EntryKind::DeployCredentialIssued.as_str(),
            "deploy_credential.issued"
        );
        assert_eq!(EntryKind::VersionRefused.as_str(), "version.refused");
        assert_eq!(EntryKind::ApprovalPending.as_str(), "approval.pending");
        assert_eq!(EntryKind::ReviewChanged.as_str(), "review.changed");
        assert_eq!(EntryKind::ChangesReviewed.as_str(), "changes.reviewed");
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
