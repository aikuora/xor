//! The loop's ports to deploys, credentials, the record and runs, through their public interfaces;
//! and the sessions routes' to the record, for their refusals.

use protocol::{Choice, Finish, ModelProvider, Tool};
use serde::Deserialize;
use serde_json::Value;

use crate::credentials::{CredentialState, model_key};
use crate::database::{StoreError, Work, unknown};
use crate::deploys::newest_agent;
use crate::governance::{DecideError, ToolName};
use crate::identity::{ActingError, Caller};
use crate::ids::{AgentSessionId, ProjectId};
use crate::metering::model_tokens_of;
use crate::platform::Platform;
use crate::record::{
    EntryKind, KeptOutcome, KeptStep, lose_model_call, record_caller_refused, session_model_steps,
};
use crate::runs::{RunState, request_session_tool_call, session_run, session_runs};

use super::super::domain::{AgentSpec, Answer, KeptAttempt, ModelStep, ToolStep, turn_prefix};
use super::super::ports::{
    Deployed, KeyState, Keys, ModelTrace, Refusals, SessionStore, Steps, ToolRun, Tools, Traces,
};

impl Refusals for Platform {
    async fn record_refused(&self, caller: &impl Caller, reason: &str) -> Result<(), ActingError> {
        let refused = (EntryKind::SessionRefused, reason);
        record_caller_refused(&self.record, caller, refused).await
    }
}

impl Deployed for Platform {
    async fn agent(
        &self,
        project: &ProjectId,
        name: &str,
    ) -> Result<Option<AgentSpec>, StoreError> {
        let Some(newest) = newest_agent(&self.deploys, project, name).await? else {
            return Ok(None);
        };
        let tools = newest
            .tools
            .into_iter()
            .map(|tool| Tool {
                name: tool.name,
                description: tool.description,
                input_schema: Value::Object(tool.input.unwrap_or_default()),
            })
            .collect();
        Ok(Some(AgentSpec {
            instructions: newest.agent.instructions,
            provider: ModelProvider {
                name: newest.provider.name,
                kind: newest.provider.kind,
            },
            model: newest.model.id,
            reasoning: newest.model.reasoning.map(reasoning),
            output: newest.model.output,
            tools,
        }))
    }
}

fn reasoning(reasoning: crate::deploys::Reasoning) -> protocol::Reasoning {
    match reasoning {
        crate::deploys::Reasoning::Low => protocol::Reasoning::Low,
        crate::deploys::Reasoning::Medium => protocol::Reasoning::Medium,
        crate::deploys::Reasoning::High => protocol::Reasoning::High,
    }
}

impl Keys for Platform {
    async fn model_key(
        &self,
        project: &ProjectId,
        provider: &ModelProvider,
    ) -> Result<KeyState, StoreError> {
        Ok(
            match model_key(&self.credentials, project, provider).await? {
                CredentialState::Live(_) => KeyState::Live,
                CredentialState::Revoked(_) => KeyState::Revoked,
                CredentialState::None => KeyState::Missing,
            },
        )
    }
}

/// An answer's content as the record keeps it.
#[derive(Deserialize)]
struct Content {
    text: String,
    choices: Vec<Choice>,
    replay: Value,
}

fn attempt(kept: KeptStep) -> Result<Option<(ModelStep, KeptAttempt)>, StoreError> {
    let Some(step) = ModelStep::parse(&kept.step) else {
        return Ok(None);
    };
    let attempt = match kept.outcome {
        KeptOutcome::Open => KeptAttempt::Open { old: kept.old },
        KeptOutcome::Failed { code } => KeptAttempt::Failed(code),
        KeptOutcome::Uncertain => KeptAttempt::Uncertain,
        KeptOutcome::Refused { reason } => KeptAttempt::Refused(reason),
        KeptOutcome::Answered { content, finish } => {
            let content = content.ok_or_else(|| unknown("an answer without its content"))?;
            let content: Content =
                serde_json::from_str(&content).map_err(|error| unknown(&error.to_string()))?;
            let finish: Finish = serde_json::from_value(Value::String(finish))
                .map_err(|error| unknown(&error.to_string()))?;
            KeptAttempt::Answered(Answer {
                text: content.text,
                choices: content.choices,
                replay: content.replay,
                finish,
            })
        }
    };
    Ok(Some((step, attempt)))
}

impl Steps for Platform {
    async fn attempts(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
        turn: u32,
    ) -> Result<Vec<(ModelStep, KeptAttempt)>, StoreError> {
        let prefix = turn_prefix(turn);
        let kept = session_model_steps(
            &self.record,
            project,
            (session, &prefix),
            self.models.time(),
        )
        .await?;
        let mut attempts = Vec::new();
        for step in kept {
            attempts.extend(attempt(step)?);
        }
        Ok(attempts)
    }

    async fn lose(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
        step: &ModelStep,
    ) -> Result<bool, StoreError> {
        let step = step.to_string();
        let kept = session_model_steps(&self.record, project, (session, &step), self.models.time())
            .await?;
        let Some(kept) = kept.into_iter().find(|kept| kept.step == step) else {
            return Ok(false);
        };
        lose_model_call(&self.record, project, (session, &kept)).await
    }
}

impl Tools for Platform {
    async fn request(
        &self,
        project: &ProjectId,
        (tool, input): (&str, &Value),
        (session, step): (&AgentSessionId, &ToolStep),
    ) -> Result<Option<ToolRun>, StoreError> {
        let Some(tool) = ToolName::parse(tool) else {
            return Ok(None);
        };
        let person = self.agents.read(project, session).await?;
        let Some(person) = person.and_then(|view| view.person) else {
            return Ok(None);
        };
        let step = step.to_string();
        let stores = (&self.runs, self, self);
        let acting = (project, &person);
        let accepted =
            match request_session_tool_call(stores, acting, (&tool, input), (session, &step)).await
            {
                Ok(accepted) => accepted,
                Err(DecideError::NoGrant) => return Ok(None),
                Err(DecideError::Store(error)) => return Err(error),
            };
        Ok(Some(match accepted.state {
            RunState::Waiting | RunState::Queued | RunState::Running => ToolRun::Going,
            RunState::Rejected => ToolRun::Rejected,
            RunState::Expired => ToolRun::Expired,
            RunState::Succeeded | RunState::Failed | RunState::Diverged => {
                let run = session_run(&self.runs, project, (session, &step)).await?;
                ToolRun::Ended {
                    succeeded: accepted.state == RunState::Succeeded,
                    output: run.and_then(|run| run.output),
                }
            }
        }))
    }
}

/// A model step as the trace shows it, with the tokens metered for it.
fn model_trace(kept: KeptStep, tokens: &[(i64, String, i64)]) -> ModelTrace {
    let (state, finish, error_code) = match kept.outcome {
        KeptOutcome::Open => ("open", None, None),
        KeptOutcome::Answered { finish, .. } => ("answered", Some(finish), None),
        KeptOutcome::Failed { code } => ("failed", None, Some(code)),
        KeptOutcome::Uncertain => ("uncertain", None, None),
        KeptOutcome::Refused { reason } => ("refused", None, Some(reason)),
    };
    let tokens = tokens
        .iter()
        .filter(|(entry, _, _)| Some(*entry) == kept.outcome_entry)
        .map(|(_, kind, quantity)| (kind.clone(), *quantity))
        .collect();
    ModelTrace {
        step: kept.step,
        state,
        start: kept.recorded_at,
        duration_ms: kept.took_ms,
        provider: kept.provider,
        model: kept.model,
        tokens,
        finish,
        error_code,
    }
}

impl Traces for Platform {
    async fn model_steps(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> Result<Vec<ModelTrace>, StoreError> {
        let kept =
            session_model_steps(&self.record, project, (session, ""), self.models.time()).await?;
        let entries: Vec<i64> = kept.iter().filter_map(|step| step.outcome_entry).collect();
        let mut work = Work::begin(&self.agents.pool, project).await?;
        let tokens = model_tokens_of(&self.metering, &mut work, &entries).await?;
        work.commit().await?;
        Ok(kept
            .into_iter()
            .map(|step| model_trace(step, &tokens))
            .collect())
    }

    async fn run_states(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> Result<Vec<(String, &'static str)>, StoreError> {
        let runs = session_runs(&self.runs, project, session).await?;
        Ok(runs
            .into_iter()
            .map(|run| (run.step, run.state.as_str()))
            .collect())
    }
}
