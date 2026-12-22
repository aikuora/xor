//! Turns under leases: two replicas never take the same turn, a replica that lost its lease writes
//! nothing more, a turn abandoned too often ends, and a turn goes on from where it stopped without
//! asking the model again for an answer the record has, even one recorded as it let go to wait.

use protocol::ModelProvider;
use serde_json::{Value, json};

use super::super::application::{Loop, Taken, take_up};
use super::super::domain::{AgentSpec, Event, KeptAttempt, ModelStep, Stop, ToolStep};
use super::super::ports::{Deployed, KeyState, Keys, Steps, ToolRun, Tools, TurnError, TurnStore};
use super::{Agents, Reply, agents_platform, says};
use crate::database::StoreError;
use crate::ids::{AgentSessionId, ProjectId};

/// Twice as many looks as the platform's pool holds connections.
const CONNECTIONS_LOOKED_ON: usize = 20;

impl Agents {
    /// Lets every lease and every wait for a model call's outcome run out.
    pub async fn expire(&self) {
        self.admin_sql("UPDATE session SET lease_until = now() - interval '1 second'")
            .await;
    }
}

#[tokio::test]
async fn two_replicas_claiming_together_never_take_the_same_turn_in_postgres() {
    let agents = agents_platform().await;
    let (first, second) = (agents.session().await, agents.session().await);
    agents.say(&first, "One.").await;
    agents.say(&second, "Two.").await;
    let (one, other) = tokio::join!(agents.claim(), agents.claim());
    let (one, other) = (one.unwrap(), other.unwrap());
    assert_ne!(one.session, other.session);
    assert!(agents.claim().await.is_none());
}

#[tokio::test]
async fn a_queued_turn_is_found_on_connections_a_projects_transactions_used_before_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "One.").await;
    // More looks than the pool has connections, each after one of the project's transactions, so
    // the look runs on connections that held the project's setting.
    for _ in 0..CONNECTIONS_LOOKED_ON {
        agents.read(&session).await;
        let projects = agents.platform.agents.projects_with_turns().await.unwrap();
        assert_eq!(
            projects.iter().map(ProjectId::as_str).collect::<Vec<_>>(),
            [agents.project()]
        );
    }
}

#[tokio::test]
async fn a_replica_that_lost_its_lease_mid_turn_writes_nothing_more_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    let lost = agents.claim().await.unwrap();
    agents.expire().await;
    let held = agents.claim().await.unwrap();
    assert_eq!(held.lease, lost.lease + 1);
    let event = Event::Answer {
        text: "Stale.".to_owned(),
        finish: "stop".to_owned(),
    };
    let store = &agents.platform.agents;
    let written = store.append(&lost, (1, "t1/a1/answer"), &event).await;
    assert!(matches!(written, Err(TurnError::Lost)));
    assert!(!store.renew(&lost).await.unwrap());
    let step = ModelStep::parse("t1/a1/1").unwrap();
    assert!(matches!(
        store.ask_as(&lost, &step).await,
        Err(TurnError::Lost)
    ));
    assert!(matches!(
        take_up(&agents.turns(), &lost).await,
        Err(TurnError::Lost)
    ));
    agents.script([says("Fresh.")]);
    let taken = take_up(&agents.turns(), &held).await;
    assert!(matches!(taken, Ok(Taken::Ended(Stop::Answered))));
    let events = agents.events(&session).await;
    assert_eq!(events[1]["event"]["text"], "Fresh.");
    assert_eq!(
        agents.kinds(&session).await,
        ["message", "answer", "turn_ended"]
    );
}

#[tokio::test]
async fn a_turn_taken_up_a_fourth_time_after_its_lease_ran_out_ends_too_long_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    for _ in 0..3 {
        agents.claim().await.unwrap();
        agents.expire().await;
    }
    let fourth = agents.claim().await.unwrap();
    let taken = take_up(&agents.turns(), &fourth).await;
    assert!(
        matches!(taken, Ok(Taken::Ended(Stop::TurnTooLong))),
        "{taken:?}"
    );
    assert_eq!(agents.ended(&session).await["reason"], "turn_too_long");
    assert_eq!(agents.asked().len(), 0);
}

#[tokio::test]
async fn a_turn_whose_replica_stopped_after_its_answer_was_recorded_reads_it_without_asking_again_in_postgres()
 {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    // A replica asks, `egress` records the answer, and the replica stops before reading it.
    let stopped = agents.claim().await.unwrap();
    let step = ModelStep::parse("t1/a1/1").unwrap();
    agents
        .platform
        .agents
        .ask_as(&stopped, &step)
        .await
        .unwrap();
    agents.answered_as_egress(&session, "t1/a1/1").await;
    agents.expire().await;
    agents.script([says("Asked again.")]);
    let taken = agents.take().await;
    assert!(
        matches!(taken[..], [Ok(Taken::Ended(Stop::Answered))]),
        "{taken:?}"
    );
    assert!(
        agents.asked().is_empty(),
        "the recorded answer was asked again"
    );
    let events = agents.events(&session).await;
    assert_eq!(events[1]["event"]["text"], "Recorded.");
    assert_eq!(agents.platformed.usage().await.len(), 2);
}

#[tokio::test]
async fn an_answer_that_broke_is_waited_for_then_marked_uncertain_and_asked_again_after_its_text_is_dropped_in_postgres()
 {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    agents.script([Reply::Hold {
        pieces: vec!["Hal".to_owned()],
    }]);
    assert!(matches!(agents.take().await[..], [Ok(Taken::Waits)]));
    assert!(
        agents.claim().await.is_none(),
        "a turn waiting for an outcome was taken up"
    );
    agents.age_record().await;
    agents.expire().await;
    agents.script([says("Hello.")]);
    agents.take().await;
    let events = agents.events(&session).await;
    assert_eq!(
        events[1]["event"],
        json!({"type": "attempt_dropped", "session_step": "t1/a1/1"})
    );
    assert_eq!(agents.kinds(&session).await[2..], ["answer", "turn_ended"]);
    let steps: Vec<_> = agents
        .asked()
        .iter()
        .map(|asked| asked["session_step"].clone())
        .collect();
    assert_eq!(steps, ["t1/a1/1", "t1/a1/2"]);
    let uncertain = agents
        .platformed
        .model_entries("model_call.uncertain")
        .await;
    assert_eq!(uncertain.len(), 1);
}

/// The platform, except that `egress` posts the held model call's outcome just after the turn read
/// the record and before it let go to wait, while it is still held.
struct OutcomeAfterRead<'a>(&'a Agents);

impl Deployed for OutcomeAfterRead<'_> {
    async fn agent(
        &self,
        project: &ProjectId,
        name: &str,
    ) -> Result<Option<AgentSpec>, StoreError> {
        self.0.platform.agent(project, name).await
    }
}

impl Keys for OutcomeAfterRead<'_> {
    async fn model_key(
        &self,
        project: &ProjectId,
        provider: &ModelProvider,
    ) -> Result<KeyState, StoreError> {
        self.0.platform.model_key(project, provider).await
    }
}

impl Steps for OutcomeAfterRead<'_> {
    async fn attempts(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
        turn: u32,
    ) -> Result<Vec<(ModelStep, KeptAttempt)>, StoreError> {
        let read = self.0.platform.attempts(project, session, turn).await?;
        let held = self.0.models.script.lock().unwrap().held.is_some();
        if held {
            self.0.answer_held("Recorded late.").await;
        }
        Ok(read)
    }

    async fn lose(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
        step: &ModelStep,
    ) -> Result<bool, StoreError> {
        self.0.platform.lose(project, session, step).await
    }
}

impl Tools for OutcomeAfterRead<'_> {
    async fn request(
        &self,
        project: &ProjectId,
        call: (&str, &Value),
        step: (&AgentSessionId, &ToolStep),
    ) -> Result<Option<ToolRun>, StoreError> {
        self.0.platform.request(project, call, step).await
    }
}

#[tokio::test]
async fn an_outcome_recorded_before_the_turn_let_go_to_wait_for_it_leaves_the_turn_due_at_once_in_postgres()
 {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    agents.script([Reply::Hold { pieces: Vec::new() }]);
    let held = agents.claim().await.unwrap();
    let racing = Loop {
        store: &agents.platform.agents,
        platform: &OutcomeAfterRead(&agents),
        models: &agents.platform.models,
        clock: &agents.clock,
    };
    let taken = take_up(&racing, &held).await;
    assert!(matches!(taken, Ok(Taken::Waits)), "{taken:?}");
    let again = agents.claim().await;
    assert!(
        again.is_some(),
        "a turn whose outcome is recorded waits until egress's limit"
    );
    let taken = take_up(&agents.turns(), &again.unwrap()).await;
    assert!(
        matches!(taken, Ok(Taken::Ended(Stop::Answered))),
        "{taken:?}"
    );
    assert_eq!(
        agents.asked().len(),
        1,
        "the recorded answer was asked again"
    );
    let events = agents.events(&session).await;
    assert_eq!(events[1]["event"]["text"], "Recorded late.");
}
