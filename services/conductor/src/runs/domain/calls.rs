//! Which of the calls a running run asks for may leave, each a step of the run: one to an endpoint
//! its tool uses, with a Grant that applies and a live credential, as the run's next call, up to
//! `CALLS_MAX`. A read is let out at once; a write waits for the approval of the person the run
//! acts for. A replayed run gets each saved step's answer back, and a call that differs from the
//! step saved at its sequence stops it.

use std::collections::BTreeSet;

use crate::governance::{Effect, Endpoint, Standing};
use crate::ids::{ApprovalId, StepId};

use super::RunState;

/// The most calls one run may make.
pub const CALLS_MAX: u32 = 16;

/// Why a run's call may not leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NotRunning,
    NotUsed,
    NoGrant,
    CredentialRevoked,
    OutOfSequence,
    TooManyCalls,
    /// The call differs from the step saved at its sequence, so the replayed run stops.
    Diverged,
    /// The step was sent and its answer is not known, so it is never sent again.
    Uncertain,
}

impl Refusal {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotRunning => "not_running",
            Self::NotUsed => "not_used",
            Self::NoGrant => "no_grant",
            Self::CredentialRevoked => "credential_revoked",
            Self::OutOfSequence => "out_of_sequence",
            Self::TooManyCalls => "too_many_calls",
            Self::Diverged => "diverged",
            Self::Uncertain => "uncertain",
        }
    }
}

/// A call of the run its record keeps, by where it went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub connector: String,
    pub method: String,
    pub path: String,
}

/// What decides one call a running run asks for, read together: the endpoint as its tool uses it,
/// whether it reads or writes, the facts it declares in the body, and where its Grant and its
/// connector's credential stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallFacts {
    pub endpoint: Endpoint,
    pub effect: Effect,
    /// `None` for a Grant a fixture keeps without a declaration.
    pub body_facts: Option<BTreeSet<String>>,
    pub grant: Standing,
    pub credential: Standing,
}

/// Whether the Grant and the credential `facts` read let the call leave now.
pub fn judge(facts: &CallFacts) -> Result<(), Refusal> {
    if facts.grant != Standing::Applies {
        return Err(Refusal::NoGrant);
    }
    if facts.credential != Standing::Applies {
        return Err(Refusal::CredentialRevoked);
    }
    Ok(())
}

/// Where a step stands: let out and not yet recorded, waiting for its approval, recorded and sent,
/// answered, sent with no answer known, or never let out because the person who asked rejected it
/// or let its approval expire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Allowed,
    Waiting,
    Sent,
    Answered,
    Uncertain,
    Rejected,
    Expired,
}

impl StepState {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "allowed" => Some(Self::Allowed),
            "waiting" => Some(Self::Waiting),
            "sent" => Some(Self::Sent),
            "answered" => Some(Self::Answered),
            "uncertain" => Some(Self::Uncertain),
            "rejected" => Some(Self::Rejected),
            "expired" => Some(Self::Expired),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Waiting => "waiting",
            Self::Sent => "sent",
            Self::Answered => "answered",
            Self::Uncertain => "uncertain",
            Self::Rejected => "rejected",
            Self::Expired => "expired",
        }
    }

    /// Where a run whose attempt ended waiting on a step in this state goes: it waits while the
    /// step does, ends as the step's answer ended it, or is queued again once the step was let out.
    pub fn run_after_wait(self) -> RunState {
        match self {
            Self::Waiting => RunState::Waiting,
            Self::Rejected => RunState::Rejected,
            Self::Expired => RunState::Expired,
            Self::Allowed | Self::Sent | Self::Answered | Self::Uncertain => RunState::Queued,
        }
    }
}

/// How a step was decided the first time its run asked for it: let out at once, as a read is, or
/// made to wait for its approval, as a write is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepDecision {
    Send,
    Wait,
}

impl StepDecision {
    pub fn of(effect: Effect) -> Self {
        match effect {
            Effect::Read => Self::Send,
            Effect::Write => Self::Wait,
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "send" => Some(Self::Send),
            "wait" => Some(Self::Wait),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Send => "send",
            Self::Wait => "wait",
        }
    }

    /// Where a new step of this decision starts.
    pub fn first(self) -> StepState {
        match self {
            Self::Send => StepState::Allowed,
            Self::Wait => StepState::Waiting,
        }
    }
}

/// A step as it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub id: StepId,
    pub sequence: u32,
    pub endpoint: Endpoint,
    /// Its facts in canonical form.
    pub facts: String,
    pub decision: StepDecision,
    pub state: StepState,
    pub approval: Option<ApprovalId>,
}

impl Step {
    /// Whether the call of `endpoint` with `facts` is this step's.
    pub fn is(&self, endpoint: &Endpoint, facts: &str) -> bool {
        self.endpoint == *endpoint && self.facts == facts
    }
}

/// What a run saved, read as one of its calls is decided: the step at the call's sequence, if any,
/// how many steps it has, and whether one of them waits for its approval or was not approved, so
/// no call after it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Steps {
    pub saved: Option<Step>,
    pub count: u32,
    pub waits: bool,
}

/// What the call route does with a call a running run asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// Send the saved step: a read not recorded yet, or an approved write.
    Send(StepId),
    /// Give back the saved step's answer; nothing leaves.
    Replay(StepId),
    /// The saved step still waits for its approval.
    Wait,
    /// Save the call as the run's next step, decided so.
    Save(StepDecision),
    Refused(Refusal),
}

/// What to do with the call `facts` describe, of `sequence`, with `asked` its facts in canonical
/// form, given what its run saved. A saved step is decided as it was; only a step that may still
/// leave is judged on its Grant and credential again, so a revocation since its approval refuses
/// it. While a step waits, the run's attempt ends there, so no call after it is saved.
pub fn next(steps: &Steps, (sequence, asked): (u32, &str), facts: &CallFacts) -> Next {
    if let Some(step) = &steps.saved {
        return again(step, asked, facts);
    }
    if let Err(refusal) = judge(facts) {
        return Next::Refused(refusal);
    }
    if sequence > CALLS_MAX {
        return Next::Refused(Refusal::TooManyCalls);
    }
    if sequence != steps.count.saturating_add(1) {
        return Next::Refused(Refusal::OutOfSequence);
    }
    if steps.waits {
        return Next::Wait;
    }
    Next::Save(StepDecision::of(facts.effect))
}

/// What to do with a call asked again at the sequence of the saved `step`.
fn again(step: &Step, asked: &str, facts: &CallFacts) -> Next {
    if !step.is(&facts.endpoint, asked) {
        return Next::Refused(Refusal::Diverged);
    }
    match step.state {
        StepState::Answered => Next::Replay(step.id.clone()),
        StepState::Sent | StepState::Uncertain => Next::Refused(Refusal::Uncertain),
        StepState::Waiting | StepState::Rejected | StepState::Expired => Next::Wait,
        StepState::Allowed => match judge(facts) {
            Ok(()) => Next::Send(step.id.clone()),
            Err(refusal) => Next::Refused(refusal),
        },
    }
}

#[cfg(test)]
mod tests;
