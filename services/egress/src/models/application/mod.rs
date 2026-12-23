//! Sends a model call of a session's turn to its provider: only a kind egress has an address for,
//! only once `conductor` recorded it, with the key `vault` opens for that provider's name and kind.
//! The answer is told line by line as it arrives, the key struck from each, on a task of its own
//! that nobody going away stops; its outcome is posted to `conductor` before its last line, so
//! whoever reads the answer to its end finds the outcome recorded, and posted again while
//! `conductor` cannot be reached, as when it restarts, within the call's limit.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use protocol::{
    ModelCallOutcome, ModelCallRecord, OUTCOME_MAX_BYTES, Outcome, Purpose, Recorded,
    RequestCheckers,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use super::domain::{
    FailureCode, Lines, ModelCallRequest, ModelFailure, ModelLine, Said, failure, fingerprint,
};
use super::ports::{Asking, Keys, Listener, PortError, Providers, Records};

/// The longest a provider's answer may take, from asking it, unless the operator shortens it.
pub const ANSWER_TIME: Duration = Duration::from_secs(600);

/// The first wait before an outcome `conductor` could not take is posted again; each next one is
/// twice as long, up to `LONGEST_WAIT`.
const FIRST_WAIT: Duration = Duration::from_millis(100);
const LONGEST_WAIT: Duration = Duration::from_secs(2);

/// Why a model call was not sent; nothing left egress.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CallError {
    #[error(
        "refused: not a request conductor signed for this model call, naming its project, session, session step, provider and model"
    )]
    NotSigned,
    #[error("egress has no address for a provider of this kind")]
    NoAddress,
    #[error("conductor refused to record the model call: {0}")]
    Refused(String),
    #[error("conductor could not be reached to record the model call: {0}")]
    Unavailable(String),
}

/// The ports a model call needs, apart so they are given as one, with the keys requests are
/// checked with.
pub struct Ports<R, K, P> {
    pub requests: RequestCheckers,
    pub records: R,
    pub keys: K,
    pub providers: P,
}

/// The use case, over its ports, with the longest an answer may take.
pub struct CallModel<R, K, P> {
    ports: Arc<Ports<R, K, P>>,
    answer_time: Duration,
}

/// The lines of a call's answer, as they come; the last is `end` or `failed`.
pub struct Answering {
    lines: UnboundedReceiver<ModelLine>,
}

impl Answering {
    /// The next line, or none once the last was told.
    pub async fn next(&mut self) -> Option<ModelLine> {
        self.lines.recv().await
    }
}

impl<R: Records, K: Keys, P: Providers> CallModel<R, K, P> {
    pub fn new(ports: Ports<R, K, P>) -> Self {
        Self {
            ports: Arc::new(ports),
            answer_time: ANSWER_TIME,
        }
    }

    /// The same use case, with answers cut at `answer_time`, as the operator or a test set it.
    #[must_use]
    pub fn with_answer_time(mut self, answer_time: Duration) -> Self {
        self.answer_time = answer_time;
        self
    }

    /// Records `asked`, once its request checks, at `now`, as one `conductor` signed for it, then
    /// sends it on a task of its own, and gives the lines of its answer.
    ///
    /// # Errors
    ///
    /// The [`CallError`] it is refused with, before anything is sent.
    pub async fn run(&self, asked: ModelCallRequest, now: i64) -> Result<Answering, CallError> {
        let signed = self
            .ports
            .requests
            .check(&asked.request, Purpose::Model, now);
        if !signed.is_ok_and(|claims| asked.is_named_by(&claims)) {
            return Err(CallError::NotSigned);
        }
        if !self.ports.providers.reaches(asked.provider.kind) {
            return Err(CallError::NoAddress);
        }
        let record = ModelCallRecord {
            project_id: asked.project_id.clone(),
            session_id: asked.session_id.clone(),
            session_step: asked.session_step.clone(),
            agent: asked.agent.clone(),
            provider: asked.provider.clone(),
            model: asked.model.clone(),
            request: asked.request.clone(),
            fingerprint: fingerprint(&asked.call),
        };
        let entry = self
            .ports
            .records
            .record(&record)
            .await
            .map_err(|error| match error {
                PortError::Refused(why) => CallError::Refused(why),
                PortError::Unavailable(why) => CallError::Unavailable(why),
            })?;
        let (sender, lines) = unbounded_channel();
        let ports = Arc::clone(&self.ports);
        let answer_time = self.answer_time;
        tokio::spawn(async move { answer(&ports, (asked, entry), sender, answer_time).await });
        Ok(Answering { lines })
    }
}

/// Opens the key, asks the provider, tells each line to `sender`, and posts the outcome before
/// the last line.
async fn answer<R: Records, K: Keys, P: Providers>(
    ports: &Ports<R, K, P>,
    (asked, entry): (ModelCallRequest, i64),
    sender: UnboundedSender<ModelLine>,
    answer_time: Duration,
) {
    let until = Instant::now() + answer_time;
    let (mut last, outcome) = match ports.keys.key(&asked.request).await {
        Ok(key) => {
            let heard = Heard {
                lines: Mutex::new(Lines::new(key.reveal())),
                sender: sender.clone(),
            };
            let asking = Asking {
                kind: asked.provider.kind,
                model: &asked.model,
                key: &key,
                call: &asked.call,
            };
            let answering = ports.providers.complete(asking, &heard);
            let answered = tokio::time::timeout(answer_time, answering)
                .await
                .unwrap_or(Err(failure(FailureCode::AnswerTooSlow)));
            let mut lines = heard.lines();
            match answered {
                Ok(ended) => {
                    let (rest, answer) = lines.answered(ended);
                    (rest, ModelCallOutcome::Answered(answer))
                }
                Err(failed) => (lines.failed(), ModelCallOutcome::Failed(failed)),
            }
        }
        Err(error) => (Vec::new(), ModelCallOutcome::Failed(unopened(&error))),
    };
    let outcome = within_bound(&asked.project_id, outcome);
    let line = match &outcome {
        ModelCallOutcome::Answered(_) => ModelLine::End(Recorded { entry_id: entry }),
        ModelCallOutcome::Failed(failed) => ModelLine::Failed(*failed),
    };
    let outcome = Outcome {
        project_id: asked.project_id,
        model_call: Some(outcome),
        connector_call: None,
    };
    post(&ports.records, entry, &outcome, until).await;
    last.push(line);
    send(&sender, last);
}

/// Posts `outcome`, and again while `conductor` cannot be reached, until `until`, the call's
/// limit from when its answer started. An outcome still not recorded is marked uncertain by
/// `conductor` once the call is older than its own limit, which is longer, so the last line is
/// told either way. A refusal is not posted again: the call has its outcome already, is uncertain
/// or is not `conductor`'s, and posting it again changes none of those.
async fn post(records: &impl Records, entry: i64, outcome: &Outcome, until: Instant) {
    let mut wait = FIRST_WAIT;
    while let Err(PortError::Unavailable(_)) = records.outcome(entry, outcome).await {
        if Instant::now() + wait >= until {
            return;
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

/// What a key `vault` did not give tells: refused, the key is not the provider's; unreachable,
/// nothing could be asked.
fn unopened(error: &PortError) -> ModelFailure {
    match error {
        PortError::Refused(_) => failure(FailureCode::KeyRefused),
        PortError::Unavailable(_) => failure(FailureCode::ProviderUnavailable),
    }
}

/// The model call's `outcome` for `project`, or the failure of an answer too large when it is over
/// what `conductor` records.
fn within_bound(project: &str, outcome: ModelCallOutcome) -> ModelCallOutcome {
    let written = Outcome {
        project_id: project.to_owned(),
        model_call: Some(outcome),
        connector_call: None,
    };
    let size = serde_json::to_vec(&written).map_or(usize::MAX, |written| written.len());
    match written.model_call {
        Some(outcome) if size <= OUTCOME_MAX_BYTES => outcome,
        _ => ModelCallOutcome::Failed(failure(FailureCode::AnswerTooLarge)),
    }
}

/// Tells `lines`; one nobody hears any more is dropped, and the call goes on to its end.
fn send(sender: &UnboundedSender<ModelLine>, lines: Vec<ModelLine>) {
    for line in lines {
        let _ = sender.send(line);
    }
}

/// What hears a provider: each thing said goes through the call's lines, and what they give is
/// told at once.
struct Heard {
    lines: Mutex<Lines>,
    sender: UnboundedSender<ModelLine>,
}

impl Heard {
    fn lines(&self) -> MutexGuard<'_, Lines> {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Listener for Heard {
    fn said(&self, said: Said) {
        let lines = self.lines().said(said);
        send(&self.sender, lines);
    }
}

#[cfg(test)]
mod tests;
