//! What a project admin or an operator does, recorded with the person or operator who did it, and
//! each version's deploy and build; how the person who asked
//! answered an approval, or that it expired; each refusal of a known person, up to a cap per
//! person; and what a revocation waits on: every call recorded through what it revoked before it,
//! until its run ended or the call outlived the time it may still take to arrive, when it is
//! marked uncertain.

use crate::database::{StoreError, Work};
use crate::governance::Scope;
use crate::identity::{ActingError, Caller};
use crate::ids::{OperatorId, PersonId, ProjectId, RevocationId, RunId, StepId, VersionId};

use super::super::domain::{EntryKind, REFUSAL_PERIOD_SECONDS, REFUSALS_MAX};
use super::super::ports::{NewEntry, RecordStore, RunCheck};
use super::entry;

/// An approval's answer, or its expiry: its run and step, the person who asked, and who answered
/// with which node of which version of its tree (`by`), who approved it when `approved`.
pub struct Answered<'a> {
    pub run: &'a RunId,
    pub step: Option<&'a StepId>,
    pub asked: Option<&'a PersonId>,
    pub by: Option<(&'a PersonId, u32, &'a str)>,
    pub approved: bool,
}

/// A refusal of a known person: of what, whose, and why.
pub struct Refused<'a> {
    pub kind: EntryKind,
    pub person: &'a PersonId,
    pub reason: &'a str,
    /// The run whose call was refused, when a run's call was.
    pub run: Option<&'a RunId>,
    /// The version whose changes were refused, when approving them was.
    pub version: Option<&'a VersionId>,
}

/// Records, as part of `work`, an approval's answer or its expiry as `kind`, so the entry commits
/// with it: the person who answered acted, and is the one who approved an approval approved.
pub async fn record_answer(
    store: &impl RecordStore,
    work: &mut Work,
    project: &ProjectId,
    (kind, answer): (EntryKind, Answered<'_>),
) -> Result<(), StoreError> {
    let person = answer.by.map(|(person, _, _)| person);
    let entry = NewEntry {
        run: Some(answer.run),
        step: answer.step,
        actor: person,
        asked: answer.asked,
        approved_by: person.filter(|_| answer.approved),
        tree: answer.by.map(|(_, version, node)| (version, node)),
        ..entry(kind)
    };
    store.append_in(work, project, entry).await.map(drop)
}

/// Records `refused` with its person and its reason, unless the person already had
/// `REFUSALS_MAX` refusals recorded within `REFUSAL_PERIOD_SECONDS`: the refused call gets the same
/// answer either way, so no answer says the cap was reached. The count and the entry are one
/// transaction that holds the person's refusals alone, so the cap holds however many come at once.
pub async fn record_refused(
    store: &impl RecordStore,
    project: &ProjectId,
    refused: Refused<'_>,
) -> Result<(), StoreError> {
    let whose = (project, refused.person);
    let (work, recorded) = store.hold_refusals(whose, REFUSAL_PERIOD_SECONDS).await?;
    append_refused(store, (work, recorded), project, refused).await
}

/// Records the refusal `kind` of `caller`'s person for `reason`, as `record_refused` does, in the
/// work that holds their refusals, once it checked that their platform token still counts; once it
/// does not, nothing is recorded and the refusal is `ActingError::Stopped`, so the request gets the
/// token's refusal.
pub async fn record_caller_refused(
    store: &impl RecordStore,
    caller: &impl Caller,
    (kind, reason): (EntryKind, &str),
) -> Result<(), ActingError> {
    let (project, person) = (caller.project(), caller.person());
    let (mut work, recorded) = store
        .hold_refusals((project, person), REFUSAL_PERIOD_SECONDS)
        .await?;
    caller.check(&mut work).await?;
    let refused = Refused {
        kind,
        person,
        reason,
        run: None,
        version: None,
    };
    Ok(append_refused(store, (work, recorded), project, refused).await?)
}

/// Appends `refused` and commits, as part of `held`, the work that holds the person's refusals and
/// how many it counted, unless they reached `REFUSALS_MAX`.
async fn append_refused(
    store: &impl RecordStore,
    (mut work, recorded): (Work, u32),
    project: &ProjectId,
    refused: Refused<'_>,
) -> Result<(), StoreError> {
    if recorded >= REFUSALS_MAX {
        return Ok(());
    }
    let entry = NewEntry {
        run: refused.run,
        version: refused.version,
        actor: Some(refused.person),
        outcome: Some(refused.reason),
        ..entry(refused.kind)
    };
    store.append_in(&mut work, project, entry).await?;
    work.commit().await
}

/// Records that `run`'s call was refused for `reason`, at the call route or here, with the person
/// the run acts for, as `record_refused` records a person's refusal, within the cap; a run that
/// acts for no one, as one made before runs named their person, records nothing.
pub async fn record_call_refused(
    (store, runs): (&impl RecordStore, &impl RunCheck),
    (project, run): (&ProjectId, &RunId),
    reason: &str,
) -> Result<(), StoreError> {
    let Some(person) = runs.person(project, run).await? else {
        return Ok(());
    };
    let refused = Refused {
        kind: EntryKind::ExternalCallRefused,
        person: &person,
        reason,
        run: Some(run),
        version: None,
    };
    record_refused(store, project, refused).await
}

/// How many exchanges through `link` may still come between a call's recording and its arrival
/// at its host: `egress` may still be waiting on the record's answer, then opens the credential in
/// `vault`, and only then sends. Each exchange fails once it outlives `link`'s call time limit, so
/// a call recorded longer ago than all of them together can no longer arrive.
const EXCHANGES_AFTER_RECORDING: u32 = 3;

/// Records, as part of `work`, that `person` did what `kind` names, about `revocation` when it is
/// one, so the entry commits with what they did.
pub async fn record_act(
    store: &impl RecordStore,
    work: &mut Work,
    project: &ProjectId,
    (kind, person): (EntryKind, &PersonId),
    revocation: Option<&RevocationId>,
) -> Result<(), StoreError> {
    let entry = NewEntry {
        actor: Some(person),
        revocation,
        ..entry(kind)
    };
    store.append_in(work, project, entry).await.map(drop)
}

/// A change of state the record keeps: its kind, the person or the operator who made it, the
/// version it is about, and its outcome's code.
#[derive(Default)]
pub struct Change<'a> {
    pub person: Option<&'a PersonId>,
    pub operator: Option<&'a OperatorId>,
    pub version: Option<&'a VersionId>,
    pub outcome: Option<&'a str>,
}

/// Records, as part of `work`, the change `kind` names, so the entry commits with it.
pub async fn record_change(
    store: &impl RecordStore,
    work: &mut Work,
    project: &ProjectId,
    (kind, change): (EntryKind, Change<'_>),
) -> Result<(), StoreError> {
    let entry = NewEntry {
        actor: change.person,
        operator: change.operator,
        version: change.version,
        outcome: change.outcome,
        ..entry(kind)
    };
    store.append_in(work, project, entry).await.map(drop)
}

/// Records that each of `runs` ended failed, refused by `revocation` before it made its call.
pub async fn record_failed_runs(
    store: &impl RecordStore,
    project: &ProjectId,
    revocation: &RevocationId,
    runs: &[RunId],
) -> Result<(), StoreError> {
    for run in runs {
        let entry = NewEntry {
            run: Some(run),
            revocation: Some(revocation),
            outcome: Some("failed"),
            ..entry(EntryKind::RunFinished)
        };
        store.append(project, entry).await?;
    }
    Ok(())
}

/// Whether every call recorded through what `scope` covers before `revocation` is done with: its
/// run ended, it has its outcome, or it was recorded longer ago than it may still take to arrive,
/// and is then marked uncertain, once.
pub async fn settled(
    store: &impl RecordStore,
    runs: &impl RunCheck,
    project: &ProjectId,
    (scope, revocation): (&Scope, &RevocationId),
) -> Result<bool, StoreError> {
    let limit = u32::try_from(link::CALL_TIME_LIMIT.as_secs())
        .unwrap_or(u32::MAX)
        .saturating_mul(EXCHANGES_AFTER_RECORDING);
    let mut done = true;
    for call in store
        .calls(project, (&scope.connector, revocation), limit)
        .await?
    {
        let Some(run) = runs.call_of(project, &call.run).await? else {
            continue;
        };
        let went = (
            call.sent.connector.as_str(),
            call.sent.method.as_str(),
            call.sent.path.as_str(),
        );
        if run.ended || call.ended || !scope.covers(&run.tool, went) {
            continue;
        }
        if call.old {
            store.append_uncertain(project, call.entry).await?;
        } else {
            done = false;
        }
    }
    Ok(done)
}
