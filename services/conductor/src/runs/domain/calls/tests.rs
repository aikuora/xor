use crate::governance::Method;
use crate::ids::{GrantId, RevocationId};

use super::*;

fn endpoint(name: &str, method: Method) -> Endpoint {
    Endpoint {
        connector: "notes".to_owned(),
        name: name.to_owned(),
        method,
        path: format!("/notes/{name}"),
    }
}

/// A call to `asked`, which reads or writes as `effect` says, with its Grant and credential live.
fn facts(asked: &Endpoint, effect: Effect) -> CallFacts {
    CallFacts {
        endpoint: asked.clone(),
        effect,
        body_facts: None,
        grant: Standing::Applies,
        credential: Standing::Applies,
    }
}

fn revoked() -> Standing {
    let grant = GrantId::parse("4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d").unwrap();
    Standing::Revoked(RevocationId::from(grant))
}

/// The step saved at `sequence` for a call to `to` with `facts`, standing at `state`.
fn saved(to: &Endpoint, (sequence, facts): (u32, &str), state: StepState) -> Step {
    Step {
        id: StepId::parse("3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b").unwrap(),
        sequence,
        endpoint: to.clone(),
        facts: facts.to_owned(),
        decision: StepDecision::Wait,
        state,
        approval: None,
    }
}

/// A run with `count` steps, `saved` at the asked call's sequence, none of which waits.
fn steps(saved: Option<&Step>, count: u32) -> Steps {
    Steps {
        saved: saved.cloned(),
        count,
        waits: false,
    }
}

#[test]
fn a_new_read_is_let_out_and_a_new_write_waits() {
    let list = endpoint("list", Method::Get);
    let create = endpoint("create", Method::Post);
    assert_eq!(
        next(&steps(None, 0), (1, ""), &facts(&list, Effect::Read)),
        Next::Save(StepDecision::Send)
    );
    assert_eq!(
        next(&steps(None, 1), (2, "{}"), &facts(&create, Effect::Write)),
        Next::Save(StepDecision::Wait)
    );
    let waiting = Steps {
        waits: true,
        ..steps(None, 1)
    };
    assert_eq!(
        next(&waiting, (2, ""), &facts(&list, Effect::Read)),
        Next::Wait,
        "a call after a waiting one is saved"
    );
    assert_eq!(StepDecision::Send.first(), StepState::Allowed);
    assert_eq!(StepDecision::Wait.first(), StepState::Waiting);
}

#[test]
fn a_call_leaves_only_while_its_grant_and_credential_allow_it() {
    let list = endpoint("list", Method::Get);
    let mut ungranted = facts(&list, Effect::Read);
    ungranted.grant = revoked();
    assert_eq!(judge(&ungranted), Err(Refusal::NoGrant));
    ungranted.grant = Standing::Missing;
    assert_eq!(
        next(&steps(None, 0), (1, ""), &ungranted),
        Next::Refused(Refusal::NoGrant)
    );
    let mut keyless = facts(&list, Effect::Read);
    keyless.credential = revoked();
    assert_eq!(
        next(&steps(None, 0), (1, ""), &keyless),
        Next::Refused(Refusal::CredentialRevoked)
    );
    let approved = saved(&list, (1, ""), StepState::Allowed);
    assert_eq!(
        next(&steps(Some(&approved), 1), (1, ""), &keyless),
        Next::Refused(Refusal::CredentialRevoked)
    );
}

#[test]
fn only_the_next_sequence_up_to_the_most_calls_is_saved() {
    let list = facts(&endpoint("list", Method::Get), Effect::Read);
    for wrong in [0, 1, 3] {
        assert_eq!(
            next(&steps(None, 1), (wrong, ""), &list),
            Next::Refused(Refusal::OutOfSequence),
            "{wrong}"
        );
    }
    assert_eq!(
        next(&steps(None, 16), (17, ""), &list),
        Next::Refused(Refusal::TooManyCalls)
    );
    assert_eq!(
        next(&steps(None, 15), (16, ""), &list),
        Next::Save(StepDecision::Send)
    );
}

/// What a replay gets at a saved step: its answer, its send once approved, its wait, or no send
/// again once sent; a call that differs from it in where it goes or in any fact diverges.
#[test]
fn a_saved_step_is_replayed_sent_once_or_waited_on_and_a_different_call_diverges() {
    let create = endpoint("create", Method::Post);
    let write = facts(&create, Effect::Write);
    let facts = r#"{"text":"hello"}"#;
    let at = |state| saved(&create, (1, facts), state);
    let id = at(StepState::Answered).id;
    for (state, expected) in [
        (StepState::Answered, Next::Replay(id.clone())),
        (StepState::Allowed, Next::Send(id)),
        (StepState::Waiting, Next::Wait),
        (StepState::Rejected, Next::Wait),
        (StepState::Expired, Next::Wait),
        (StepState::Sent, Next::Refused(Refusal::Uncertain)),
        (StepState::Uncertain, Next::Refused(Refusal::Uncertain)),
    ] {
        assert_eq!(
            next(&steps(Some(&at(state)), 1), (1, facts), &write),
            expected
        );
    }
    let answered = at(StepState::Answered);
    assert_eq!(
        next(
            &steps(Some(&answered), 1),
            (1, r#"{"text":"other"}"#),
            &write
        ),
        Next::Refused(Refusal::Diverged)
    );
    let elsewhere = self::facts(&endpoint("remove", Method::Delete), Effect::Write);
    assert_eq!(
        next(&steps(Some(&answered), 1), (1, facts), &elsewhere),
        Next::Refused(Refusal::Diverged)
    );
}

#[test]
fn states_and_decisions_read_back() {
    for state in [
        StepState::Allowed,
        StepState::Waiting,
        StepState::Sent,
        StepState::Answered,
        StepState::Uncertain,
    ] {
        assert_eq!(StepState::parse(state.as_str()), Some(state));
    }
    for decision in [StepDecision::Send, StepDecision::Wait] {
        assert_eq!(StepDecision::parse(decision.as_str()), Some(decision));
    }
    assert_eq!(StepState::parse("approved"), None);
}

#[test]
fn refusals_have_the_names_the_work_contract_lists() {
    // A new refusal does not compile here until it is matched: list it in the contract too.
    let listed = |refusal: Refusal| match refusal {
        Refusal::NotRunning
        | Refusal::NotUsed
        | Refusal::NoGrant
        | Refusal::CredentialRevoked
        | Refusal::OutOfSequence
        | Refusal::TooManyCalls
        | Refusal::Diverged
        | Refusal::Uncertain => protocol::CALL_REFUSALS.contains(&refusal.as_str()),
    };
    let every = [
        Refusal::NotRunning,
        Refusal::NotUsed,
        Refusal::NoGrant,
        Refusal::CredentialRevoked,
        Refusal::OutOfSequence,
        Refusal::TooManyCalls,
        Refusal::Diverged,
        Refusal::Uncertain,
    ];
    assert!(every.into_iter().all(listed));
    assert_eq!(every.len(), protocol::CALL_REFUSALS.len());
}

#[test]
fn a_run_whose_attempt_ended_waiting_goes_where_its_step_stands() {
    let after = |state: StepState| state.run_after_wait();
    assert_eq!(after(StepState::Waiting), RunState::Waiting);
    assert_eq!(after(StepState::Rejected), RunState::Rejected);
    assert_eq!(after(StepState::Expired), RunState::Expired);
    for let_out in [
        StepState::Allowed,
        StepState::Sent,
        StepState::Answered,
        StepState::Uncertain,
    ] {
        assert_eq!(after(let_out), RunState::Queued);
    }
}
