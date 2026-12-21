//! One tool the model chose: kept as a durable call once its answer is recorded, then run as any
//! tool call is, through governance's Grant and, for a write, its approval, which only a person
//! gives through the platform API: the loop has no way to one. A turn whose tool call waits for its
//! run lets go of it and holds no process; the run's end queues it again.

use protocol::Choice;

use super::super::domain::{Event, Ran, ToolStep, origin, runnable};
use super::super::ports::{Clock, Models, ToolRun, TurnError};
use super::turn::Turn;
use super::{Loop, Modules, Stores};

impl<S: Stores, P: Modules, M: Models, C: Clock> Loop<'_, S, P, M, C> {
    /// What the tool chosen as `step` gave, or `None` once the turn waits for its run.
    pub(super) async fn choose(
        &self,
        turn: &Turn<'_>,
        step: ToolStep,
        choice: &Choice,
    ) -> Result<Option<Ran>, TurnError> {
        let id = step.to_string();
        let call = Event::ToolCall {
            tool_call_id: id.clone(),
            tool: choice.tool.clone(),
            input: choice.input.clone(),
        };
        self.keep(turn, &step, &call).await?;
        if let Some(ran) = turn.kept_result(&id) {
            return Ok(Some(ran));
        }
        let offered = turn.offered.iter().any(|tool| tool.name == choice.tool);
        let ran = if !offered {
            Ran::not_offered(&choice.tool)
        } else if !runnable(&choice.input) {
            Ran::invalid_input()
        } else {
            match self.run(turn, step, choice).await? {
                Some(ran) => ran,
                None => return Ok(None),
            }
        };
        self.keep(turn, &step, &ran.event(&id)).await?;
        Ok(Some(ran))
    }

    /// The tool call's run, asked for once: what it gave once it ended, or `None` once the turn let
    /// go of itself to wait for it.
    async fn run(
        &self,
        turn: &Turn<'_>,
        step: ToolStep,
        choice: &Choice,
    ) -> Result<Option<Ran>, TurnError> {
        let held = turn.held;
        let call = (choice.tool.as_str(), &choice.input);
        let asked = (&held.session, &step);
        let Some(run) = self.platform.request(&held.project, call, asked).await? else {
            return Ok(Some(Ran::no_grant(&choice.tool)));
        };
        match run {
            ToolRun::Ended { succeeded, output } => {
                Ok(Some(Ran::ended(succeeded, output.as_deref())))
            }
            ToolRun::Waiting(approval) => {
                if let Some(approval) = approval {
                    let waiting = Event::ToolWaiting {
                        tool_call_id: step.to_string(),
                        approval_id: approval.to_string(),
                    };
                    self.keep(turn, &step, &waiting).await?;
                }
                self.wait(turn, step, choice).await
            }
            ToolRun::Going => self.wait(turn, step, choice).await,
        }
    }

    /// Lets the turn go until the run `step` started ends, unless it ended already, in which case
    /// what it gave.
    async fn wait(
        &self,
        turn: &Turn<'_>,
        step: ToolStep,
        choice: &Choice,
    ) -> Result<Option<Ran>, TurnError> {
        if self.store.release(turn.held, &step).await? {
            return Ok(None);
        }
        let held = turn.held;
        let call = (choice.tool.as_str(), &choice.input);
        match self
            .platform
            .request(&held.project, call, (&held.session, &step))
            .await?
        {
            Some(ToolRun::Ended { succeeded, output }) => {
                Ok(Some(Ran::ended(succeeded, output.as_deref())))
            }
            _ => Err(TurnError::Lost),
        }
    }

    async fn keep(&self, turn: &Turn<'_>, step: &ToolStep, event: &Event) -> Result<(), TurnError> {
        let origin = origin(step, event.kind());
        self.store
            .append(turn.held, (turn.number, &origin), event)
            .await
    }
}
