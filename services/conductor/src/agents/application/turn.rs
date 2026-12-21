//! Takes a turn as far as it goes in one replica: the tools it offers fixed before anything is
//! read, then each answer of the model and each tool it chose, one after another in the model's
//! order, until the model answers without choosing, a tool call waits for its run, or a limit
//! ends it. Every step is read from the record, the runs and the session's events before it is
//! done, so a turn taken up again does nothing twice.

use std::time::Duration;

use protocol::{Finish, Tool, ToolResult};
use tokio::time::Instant;

use super::super::domain::{
    Answer, Done, Event, Kept, MAX_ANSWERS, MAX_CHOICES, Ran, Stop, TAKEN_AT_MOST, TURN_SECONDS,
    ToolStep, answer_origin,
};
use super::super::ports::{Clock, Held, Models, TurnError, TurnState};
use super::answer::Answered;
use super::{Loop, Modules, Stores};

/// How a take-up of a turn ended in this replica: the turn ended, or it waits, holding nothing,
/// for a run or a model call's outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    Ended(Stop),
    Waits,
}

/// A turn as one take-up of it goes: what it holds, its number, its agent, the tools it offers,
/// the session's events, its answers so far, the model step it asks and whether its text was
/// shown, and when its time runs out.
pub(super) struct Turn<'h> {
    pub held: &'h Held,
    pub number: u32,
    pub agent: String,
    pub offered: Vec<Tool>,
    pub past: Vec<Kept>,
    pub done: Vec<Done>,
    pub asking: Option<String>,
    pub shown: bool,
    pub deadline: Instant,
}

impl Turn<'_> {
    pub fn expired(&self) -> bool {
        Instant::now() >= self.deadline
    }

    /// The tool result kept for `tool_call_id` by an earlier take-up, if one was.
    pub fn kept_result(&self, tool_call_id: &str) -> Option<Ran> {
        self.past
            .iter()
            .filter_map(|kept| Ran::of_event(&kept.event))
            .find_map(|(id, ran)| (id == tool_call_id).then_some(ran))
    }
}

/// How a turn's answers went: it stops for a reason, or waits.
pub(super) enum Cycle {
    Stops(Stop),
    Waits,
}

impl<S: Stores, P: Modules, M: Models, C: Clock> Loop<'_, S, P, M, C> {
    /// Takes the turn `held` holds as far as it goes.
    ///
    /// # Errors
    ///
    /// A store that failed, or the lease lost to another replica; the turn then goes on wherever
    /// it is taken up next.
    pub async fn take(&self, held: &Held) -> Result<Taken, TurnError> {
        let state = self.store.turn(held).await?;
        let number = state.turn;
        let cycle = match self.begin(held, state).await? {
            Ok(mut turn) => self.cycle(&mut turn).await?,
            Err(stop) => Cycle::Stops(stop),
        };
        match cycle {
            Cycle::Waits => Ok(Taken::Waits),
            Cycle::Stops(stop) => {
                self.store.end(held, number, &stop.event()).await?;
                Ok(Taken::Ended(stop))
            }
        }
    }

    /// The turn as this take-up begins it, or why it ends at once: taken up too often, out of
    /// time, or its agent gone. Its tools are fixed the first time, before any content is read.
    async fn begin<'h>(
        &self,
        held: &'h Held,
        state: TurnState,
    ) -> Result<Result<Turn<'h>, Stop>, TurnError> {
        if state.abandoned >= TAKEN_AT_MOST || state.elapsed_seconds >= TURN_SECONDS {
            return Ok(Err(Stop::TurnTooLong));
        }
        let Some(agent) = self.platform.agent(&held.project, &state.agent).await? else {
            return Ok(Err(Stop::AgentGone));
        };
        let offered = if let Some(offered) = state.offered {
            offered
        } else {
            self.store.offer(held, &agent.tools).await?;
            agent.tools
        };
        let past = self.store.history(&held.project, &held.session).await?;
        let left = TURN_SECONDS.saturating_sub(state.elapsed_seconds);
        Ok(Ok(Turn {
            held,
            number: state.turn,
            agent: state.agent,
            offered,
            past,
            done: Vec::new(),
            asking: state.model_step,
            shown: state.shown,
            deadline: Instant::now() + Duration::from_secs(left),
        }))
    }

    async fn cycle(&self, turn: &mut Turn<'_>) -> Result<Cycle, TurnError> {
        for number in 1..=MAX_ANSWERS {
            let answer = match self.answer(turn, number).await? {
                Answered::Got(answer) => answer,
                Answered::Stops(stop) => return Ok(Cycle::Stops(stop)),
                Answered::Waits => return Ok(Cycle::Waits),
            };
            if let Some(stop) = self.kept_answer(turn, number, &answer).await? {
                return Ok(Cycle::Stops(stop));
            }
            match self.run_choices(turn, number, &answer).await? {
                Ok(results) => turn.done.push(Done { answer, results }),
                Err(cycle) => return Ok(cycle),
            }
        }
        Ok(Cycle::Stops(Stop::TooManyAnswers))
    }

    /// Keeps the `number`-th answer, unless it was cut at the output limit; why the turn stops with
    /// it, if it does: cut, answered without choosing a tool, or choosing too many.
    async fn kept_answer(
        &self,
        turn: &Turn<'_>,
        number: u32,
        answer: &Answer,
    ) -> Result<Option<Stop>, TurnError> {
        if answer.finish == Finish::OutputLimit {
            return Ok(Some(Stop::OutputLimit));
        }
        self.keep_answer(turn, number, answer).await?;
        Ok(if answer.choices.is_empty() {
            Some(Stop::Answered)
        } else if answer.choices.len() > MAX_CHOICES {
            Some(Stop::TooManyToolCalls)
        } else {
            None
        })
    }

    /// What each tool the `number`-th answer chose gave, in the model's order, or how the turn goes
    /// on once one waits for its run or the turn's time ran out.
    async fn run_choices(
        &self,
        turn: &Turn<'_>,
        number: u32,
        answer: &Answer,
    ) -> Result<Result<Vec<ToolResult>, Cycle>, TurnError> {
        let mut results = Vec::new();
        for (index, choice) in answer.choices.iter().enumerate() {
            if turn.expired() {
                return Ok(Err(Cycle::Stops(Stop::TurnTooLong)));
            }
            let step = ToolStep {
                turn: turn.number,
                answer: number,
                choice: u32::try_from(index + 1).unwrap_or(u32::MAX),
            };
            let Some(ran) = self.choose(turn, step, choice).await? else {
                return Ok(Err(Cycle::Waits));
            };
            results.push(ran.result(&choice.id));
        }
        Ok(Ok(results))
    }

    /// Keeps the whole answer as an event when it says something or ends the turn.
    async fn keep_answer(
        &self,
        turn: &Turn<'_>,
        number: u32,
        answer: &Answer,
    ) -> Result<(), TurnError> {
        if answer.text.is_empty() && !answer.choices.is_empty() {
            return Ok(());
        }
        let event = Event::Answer {
            text: answer.text.clone(),
            finish: answer.finish.as_str().to_owned(),
        };
        let origin = answer_origin(turn.number, number);
        self.store
            .append(turn.held, (turn.number, &origin), &event)
            .await
    }
}
