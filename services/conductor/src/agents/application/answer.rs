//! One answer of the model in a turn: read from the record when an attempt has it, and otherwise
//! asked through `egress` as the next attempt, each its own session step, with its text sent live
//! as it comes; an answer that broke is waited for without holding the turn, and one `egress` can
//! no longer answer is marked uncertain and asked again.

use protocol::{ModelCallRequest, ModelClaims, ModelLine};

use super::super::domain::{
    Answer, Attempt, Event, INPUT_TOO_LONG, KeptAttempt, MAX_ATTEMPTS, ModelStep, Next, Seen, Stop,
    conversation, next, origin, pieces,
};
use super::super::ports::{AskError, Clock, KeyState, Lines, Models, TurnError};
use super::turn::Turn;
use super::{Loop, Modules, Stores};

/// The seconds before `egress` is asked again once it could not be reached.
const UNREACHABLE_SECONDS: u32 = 1;
/// The code a turn ends with once `egress` could not be reached for every attempt.
const UNREACHABLE: &str = "provider_unavailable";
/// The code a turn ends with when `egress` cannot send the call at all.
const UNSENDABLE: &str = "provider_refused";

/// How an answer went: the model gave it, the turn stops, or the turn waits for its outcome.
pub(super) enum Answered {
    Got(Answer),
    Stops(Stop),
    Waits,
}

/// What is left to do for an answer once the record was read.
enum Settled {
    Done(Answered),
    Again,
    /// Ask as this attempt, after these seconds, once the shown text of this one is dropped.
    Ask((u32, u32, Option<u32>)),
}

/// How asking `egress` went.
enum Asked {
    /// It answered, to its end or until it broke, with the `Retry-After` of its failure, if any.
    Streamed(Option<u32>),
    /// The record refused the call, and keeps why.
    Refused,
    Unreachable,
    Stop(Stop),
}

fn refused(error: AskError) -> Asked {
    match error {
        AskError::Refused => Asked::Refused,
        AskError::NoAddress | AskError::Invalid => {
            Asked::Stop(Stop::ProviderFailed(UNSENDABLE.to_owned()))
        }
        AskError::TooLarge => Asked::Stop(Stop::ProviderFailed(INPUT_TOO_LONG.to_owned())),
        AskError::Unavailable => Asked::Unreachable,
    }
}

impl<S: Stores, P: Modules, M: Models, C: Clock> Loop<'_, S, P, M, C> {
    /// The model's `number`-th answer of the turn.
    pub(super) async fn answer(
        &self,
        turn: &mut Turn<'_>,
        number: u32,
    ) -> Result<Answered, TurnError> {
        let mut seen = Seen::default();
        let mut unreachable = 0;
        loop {
            let (attempts, too_long) = self.attempts(turn, number).await?;
            seen.too_long = too_long;
            seen.shown = shown(turn, number, &attempts);
            let ask = match self.settle(turn, number, next(&attempts, &seen)).await? {
                Settled::Done(answered) => return Ok(answered),
                Settled::Again => continue,
                Settled::Ask(ask) => ask,
            };
            let asked = self.attempt(turn, (number, ask), too_long > 0).await?;
            match self.went(asked, &mut unreachable).await {
                Ok(retry_after) => seen.retry_after = retry_after,
                Err(stop) => return Ok(Answered::Stops(stop)),
            }
        }
    }

    /// What `next` leaves to do: the answer settled, its next step read again once an attempt was
    /// marked uncertain, or an attempt to ask.
    async fn settle(&self, turn: &Turn<'_>, number: u32, next: Next) -> Result<Settled, TurnError> {
        Ok(match next {
            Next::Answered(answer) => Settled::Done(Answered::Got(answer)),
            Next::Stop(stop) => Settled::Done(Answered::Stops(stop)),
            Next::Lost => return Err(TurnError::Lost),
            Next::Wait => {
                self.await_outcome(turn, number).await?;
                Settled::Done(Answered::Waits)
            }
            Next::Lose(attempt) => {
                let step = model_step(turn, number, attempt);
                let held = turn.held;
                self.platform
                    .lose(&held.project, &held.session, &step)
                    .await?;
                Settled::Again
            }
            Next::Ask {
                attempt,
                after_seconds,
                dropped,
            } => Settled::Ask((attempt, after_seconds, dropped)),
        })
    }

    /// Lets the turn go until the outcome of the `number`-th answer's attempt under way comes. An
    /// outcome recorded after the record was read, while the turn was still held, queued nothing,
    /// so the record is read again once the turn is let go, and the turn is queued again at once
    /// when its outcome is there.
    async fn await_outcome(&self, turn: &Turn<'_>, number: u32) -> Result<(), TurnError> {
        let held = turn.held;
        self.store
            .await_outcome(held, self.models.outcome_seconds())
            .await?;
        let (attempts, _) = self.attempts(turn, number).await?;
        if !matches!(next(&attempts, &Seen::default()), Next::Wait) {
            self.store.queue_again(held).await?;
        }
        Ok(())
    }

    /// The `Retry-After` an attempt's failure named, once it was asked; why the turn stops once
    /// it named one, or once `egress` could not be reached for every attempt, counted in
    /// `unreachable`, waiting between them.
    async fn went(&self, asked: Asked, unreachable: &mut u32) -> Result<Option<u32>, Stop> {
        match asked {
            Asked::Streamed(retry_after) => Ok(retry_after),
            Asked::Refused => Ok(None),
            Asked::Stop(stop) => Err(stop),
            Asked::Unreachable => {
                *unreachable += 1;
                if *unreachable >= MAX_ATTEMPTS {
                    return Err(Stop::ProviderFailed(UNREACHABLE.to_owned()));
                }
                self.clock.sleep(UNREACHABLE_SECONDS).await;
                Ok(None)
            }
        }
    }

    /// The attempts of the turn's `number`-th answer, and how many attempts of the turn failed
    /// with an input too long.
    async fn attempts(
        &self,
        turn: &Turn<'_>,
        number: u32,
    ) -> Result<(Vec<Attempt>, usize), TurnError> {
        let held = turn.held;
        let kept = self
            .platform
            .attempts(&held.project, &held.session, turn.number)
            .await?;
        let too_long = kept
            .iter()
            .filter(|(_, kept)| matches!(kept, KeptAttempt::Failed(code) if code == INPUT_TOO_LONG))
            .count();
        let attempts = kept
            .into_iter()
            .filter(|(step, _)| step.answer == number)
            .map(|(step, kept)| Attempt {
                number: step.attempt,
                kept,
            })
            .collect();
        Ok((attempts, too_long))
    }

    /// Asks as the attempt `attempt` of the `number`-th answer, once the shown text of `dropped`
    /// is dropped and `after_seconds` passed.
    async fn attempt(
        &self,
        turn: &mut Turn<'_>,
        (number, (attempt, after_seconds, dropped)): (u32, (u32, u32, Option<u32>)),
        trim: bool,
    ) -> Result<Asked, TurnError> {
        if let Some(dropped) = dropped {
            let step = model_step(turn, number, dropped);
            let event = Event::AttemptDropped {
                session_step: step.to_string(),
            };
            let origin = origin(&step, event.kind());
            self.store
                .append(turn.held, (turn.number, &origin), &event)
                .await?;
        }
        self.clock.sleep(after_seconds).await;
        if turn.expired() {
            return Ok(Asked::Stop(Stop::TurnTooLong));
        }
        self.ask(turn, model_step(turn, number, attempt), trim)
            .await
    }

    /// Asks the newest version's model of the turn's agent for `step`, only while its provider's
    /// key is live, and sends its text live as it comes.
    async fn ask(
        &self,
        turn: &mut Turn<'_>,
        step: ModelStep,
        trim: bool,
    ) -> Result<Asked, TurnError> {
        let held = turn.held;
        let Some(agent) = self.platform.agent(&held.project, &turn.agent).await? else {
            return Ok(Asked::Stop(Stop::AgentGone));
        };
        match self
            .platform
            .model_key(&held.project, &agent.provider)
            .await?
        {
            KeyState::Missing => return Ok(Asked::Stop(Stop::KeyMissing)),
            KeyState::Revoked => return Ok(Asked::Stop(Stop::KeyRevoked)),
            KeyState::Live => {}
        }
        self.store.ask_as(held, &step).await?;
        turn.asking = Some(step.to_string());
        turn.shown = false;
        let call = conversation(
            &agent,
            &turn.offered,
            (&turn.past, turn.number),
            &turn.done,
            trim,
        );
        let claims = ModelClaims {
            session_id: held.session.to_string(),
            session_step: step.to_string(),
            provider: agent.provider.clone(),
            model: agent.model.clone(),
        };
        let signed = match self.models.sign(&held.project, claims) {
            Ok(signed) => signed,
            Err(error) => return Ok(refused(error)),
        };
        let request = ModelCallRequest {
            project_id: held.project.to_string(),
            session_id: held.session.to_string(),
            session_step: step.to_string(),
            agent: turn.agent.clone(),
            provider: agent.provider,
            model: agent.model,
            request: signed,
            call,
        };
        match self.models.ask(&request).await {
            Ok(lines) => self.stream(turn, &step, lines).await,
            Err(error) => Ok(refused(error)),
        }
    }

    /// Reads the answer's lines to their end, sending its text live in pieces; a tool chosen and
    /// the end are read back from the record, where they are whole.
    async fn stream(
        &self,
        turn: &mut Turn<'_>,
        step: &ModelStep,
        mut lines: impl Lines,
    ) -> Result<Asked, TurnError> {
        let mut retry_after = None;
        while let Some(batch) = lines.next().await {
            let (text, failed) = gathered(batch);
            retry_after = failed.or(retry_after);
            if text.is_empty() {
                continue;
            }
            if !turn.shown {
                self.store.shown(turn.held).await?;
                turn.shown = true;
            }
            for piece in pieces(&text) {
                self.store.publish(turn.held, (step, piece)).await?;
            }
        }
        Ok(Asked::Streamed(retry_after))
    }
}

/// The text of `batch`, and the `Retry-After` of its failure, if any.
fn gathered(batch: Vec<ModelLine>) -> (String, Option<u32>) {
    let mut text = String::new();
    let mut retry_after = None;
    for line in batch {
        match line {
            ModelLine::Text(piece) => text.push_str(&piece.text),
            ModelLine::Failed(failure) => retry_after = failure.retry_after,
            ModelLine::Choice(_) | ModelLine::End(_) => {}
        }
    }
    (text, retry_after)
}

fn model_step(turn: &Turn<'_>, answer: u32, attempt: u32) -> ModelStep {
    ModelStep {
        turn: turn.number,
        answer,
        attempt,
    }
}

/// Whether text of the latest of `attempts` was shown.
fn shown(turn: &Turn<'_>, number: u32, attempts: &[Attempt]) -> bool {
    let Some(latest) = attempts.iter().map(|attempt| attempt.number).max() else {
        return false;
    };
    let step = model_step(turn, number, latest).to_string();
    turn.shown && turn.asking.as_deref() == Some(step.as_str())
}
