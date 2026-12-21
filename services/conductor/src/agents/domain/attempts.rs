//! What a turn does next for one answer of the model, from how the record keeps its attempts: a
//! recorded answer is read and never asked again, a call under way is waited for, one `egress`
//! can no longer answer is marked uncertain and asked again, a failure the provider may get over
//! before any text was shown is retried, and anything else ends the turn naming why.

use protocol::{Choice, Finish};
use serde_json::Value;

use super::events::Stop;

/// The most attempts at one answer: the first and 3 retries.
pub const MAX_ATTEMPTS: u32 = 4;
/// The seconds before each retry when the provider names none: after the first, second and third
/// attempt.
const BACKOFF_SECONDS: [u32; 3] = [1, 2, 4];
/// The longest a provider's `Retry-After` is waited, in seconds.
pub const RETRY_AFTER_MAX_SECONDS: u32 = 30;
/// The failures a later attempt may get over, when no text of the failed one was shown.
const PASSING: [&str; 2] = ["provider_unavailable", "rate_limited"];
/// The failure of an input longer than the model reads: asked once more with fewer earlier turns.
pub const INPUT_TOO_LONG: &str = "input_too_long";
/// The code a turn ends with once every attempt was lost.
const LOST: &str = "provider_unavailable";
/// The code a turn ends with when the record keeps refusing the newest version's model.
const REFUSED: &str = "provider_refused";

/// A model's answer as the record keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub text: String,
    pub choices: Vec<Choice>,
    pub replay: Value,
    pub finish: Finish,
}

/// How an attempt stands in the record.
#[derive(Debug, Clone, PartialEq)]
pub enum Kept {
    /// Recorded without an outcome; old once `egress` can no longer post one.
    Open {
        old: bool,
    },
    Answered(Answer),
    /// Failed with this code.
    Failed(String),
    Uncertain,
    /// Refused before it left, for this reason.
    Refused(String),
}

/// One attempt, by its number, as the record keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct Attempt {
    pub number: u32,
    pub kept: Kept,
}

/// What the turn knows beside the record: whether text of the latest attempt was shown, the
/// `Retry-After` its failure named, and how many attempts of the turn failed `input_too_long`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seen {
    pub shown: bool,
    pub retry_after: Option<u32>,
    pub too_long: usize,
}

/// What to do next for the answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    /// Go on with this answer.
    Answered(Answer),
    /// Ask as this attempt, after this many seconds, once the shown text of `dropped` is dropped.
    Ask {
        attempt: u32,
        after_seconds: u32,
        dropped: Option<u32>,
    },
    /// Wait for the outcome of the call under way.
    Wait,
    /// Mark this attempt uncertain: `egress` can no longer post its outcome.
    Lose(u32),
    Stop(Stop),
    /// The record refused the attempt for a reason only a lost lease explains.
    Lost,
}

/// The attempt that stands for its number: what was recorded before it left over a refusal, and the
/// latest refusal otherwise.
fn latest(attempts: &[Attempt]) -> Option<&Attempt> {
    let number = attempts.iter().map(|attempt| attempt.number).max()?;
    let mut of_number = attempts.iter().filter(|attempt| attempt.number == number);
    of_number
        .clone()
        .find(|attempt| !matches!(attempt.kept, Kept::Refused(_)))
        .or_else(|| of_number.next_back())
}

/// Another attempt after `number`, or the turn's end once every attempt is spent.
fn again(number: u32, after_seconds: u32, dropped: Option<u32>, spent: Stop) -> Next {
    if number < MAX_ATTEMPTS {
        Next::Ask {
            attempt: number + 1,
            after_seconds,
            dropped,
        }
    } else {
        Next::Stop(spent)
    }
}

/// The seconds before the attempt after `number`: the provider's `Retry-After` up to its limit,
/// or the backoff.
fn delay(number: u32, retry_after: Option<u32>) -> u32 {
    let index = usize::try_from(number.saturating_sub(1)).unwrap_or(usize::MAX);
    let backoff = BACKOFF_SECONDS
        .get(index)
        .or(BACKOFF_SECONDS.last())
        .copied()
        .unwrap_or_default();
    retry_after.map_or(backoff, |seconds| seconds.min(RETRY_AFTER_MAX_SECONDS))
}

fn failed(number: u32, code: &str, seen: &Seen) -> Next {
    let stop = Stop::ProviderFailed(code.to_owned());
    if PASSING.contains(&code) && !seen.shown {
        return again(number, delay(number, seen.retry_after), None, stop);
    }
    if code == INPUT_TOO_LONG && seen.too_long == 1 {
        return again(number, 0, None, stop);
    }
    Next::Stop(stop)
}

fn refused(number: u32, reason: &str) -> Next {
    match reason {
        "key_missing" => Next::Stop(Stop::KeyMissing),
        "key_revoked" => Next::Stop(Stop::KeyRevoked),
        "not_newest" => again(number, 0, None, Stop::ProviderFailed(REFUSED.to_owned())),
        _ => Next::Lost,
    }
}

/// What to do next for an answer whose attempts the record keeps as `attempts`.
pub fn next(attempts: &[Attempt], seen: &Seen) -> Next {
    let Some(latest) = latest(attempts) else {
        return Next::Ask {
            attempt: 1,
            after_seconds: 0,
            dropped: None,
        };
    };
    let number = latest.number;
    match &latest.kept {
        Kept::Answered(answer) => Next::Answered(answer.clone()),
        Kept::Open { old: false } => Next::Wait,
        Kept::Open { old: true } => Next::Lose(number),
        Kept::Uncertain => {
            let dropped = seen.shown.then_some(number);
            again(number, 0, dropped, Stop::ProviderFailed(LOST.to_owned()))
        }
        Kept::Failed(code) => failed(number, code, seen),
        Kept::Refused(reason) => refused(number, reason),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attempt(number: u32, kept: Kept) -> Attempt {
        Attempt { number, kept }
    }

    fn failure(number: u32, code: &str) -> Attempt {
        attempt(number, Kept::Failed(code.to_owned()))
    }

    fn ask(attempt: u32, after_seconds: u32, dropped: Option<u32>) -> Next {
        Next::Ask {
            attempt,
            after_seconds,
            dropped,
        }
    }

    fn answer() -> Answer {
        Answer {
            text: "done".to_owned(),
            choices: Vec::new(),
            replay: Value::Null,
            finish: Finish::Stop,
        }
    }

    fn provider_failed(code: &str) -> Next {
        Next::Stop(Stop::ProviderFailed(code.to_owned()))
    }

    #[test]
    fn an_answer_is_asked_once_and_a_recorded_one_is_read() {
        let seen = Seen::default();
        assert_eq!(next(&[], &seen), ask(1, 0, None));
        let answered = [
            failure(1, "rate_limited"),
            attempt(2, Kept::Answered(answer())),
        ];
        assert_eq!(next(&answered, &seen), Next::Answered(answer()));
    }

    #[test]
    fn a_passing_failure_before_any_text_is_retried_three_times_after_1_2_and_4_seconds() {
        let seen = Seen::default();
        let mut attempts = Vec::new();
        for (number, seconds) in [(1, 1), (2, 2), (3, 4)] {
            attempts.push(failure(number, "provider_unavailable"));
            assert_eq!(next(&attempts, &seen), ask(number + 1, seconds, None));
        }
        attempts.push(failure(4, "provider_unavailable"));
        assert_eq!(
            next(&attempts, &seen),
            provider_failed("provider_unavailable")
        );
    }

    #[test]
    fn a_retry_after_is_waited_up_to_30_seconds() {
        let limited = [failure(1, "rate_limited")];
        let asked = |retry_after| {
            let seen = Seen {
                retry_after: Some(retry_after),
                ..Seen::default()
            };
            next(&limited, &seen)
        };
        assert_eq!(asked(7), ask(2, 7, None));
        assert_eq!(asked(120), ask(2, 30, None));
    }

    #[test]
    fn a_failure_after_text_was_shown_or_of_another_code_ends_the_turn() {
        let shown = Seen {
            shown: true,
            ..Seen::default()
        };
        let limited = [failure(1, "rate_limited")];
        assert_eq!(next(&limited, &shown), provider_failed("rate_limited"));
        let refused = [failure(1, "key_refused")];
        assert_eq!(
            next(&refused, &Seen::default()),
            provider_failed("key_refused")
        );
    }

    #[test]
    fn an_input_too_long_is_asked_once_more_only() {
        let first = Seen {
            too_long: 1,
            ..Seen::default()
        };
        let long = [failure(1, INPUT_TOO_LONG)];
        assert_eq!(next(&long, &first), ask(2, 0, None));
        let again = Seen {
            too_long: 2,
            ..Seen::default()
        };
        let twice = [failure(1, INPUT_TOO_LONG), failure(2, INPUT_TOO_LONG)];
        assert_eq!(next(&twice, &again), provider_failed(INPUT_TOO_LONG));
    }

    #[test]
    fn a_call_under_way_is_waited_for_and_a_lost_one_asked_again_after_dropping_its_text() {
        let seen = Seen::default();
        assert_eq!(
            next(&[attempt(1, Kept::Open { old: false })], &seen),
            Next::Wait
        );
        assert_eq!(
            next(&[attempt(1, Kept::Open { old: true })], &seen),
            Next::Lose(1)
        );
        let lost = [attempt(1, Kept::Uncertain)];
        assert_eq!(next(&lost, &seen), ask(2, 0, None));
        let shown = Seen {
            shown: true,
            ..Seen::default()
        };
        assert_eq!(next(&lost, &shown), ask(2, 0, Some(1)));
        let spent = [attempt(4, Kept::Uncertain)];
        assert_eq!(next(&spent, &seen), provider_failed("provider_unavailable"));
    }

    #[test]
    fn a_refused_call_names_its_key_or_asks_the_newest_model_again() {
        let seen = Seen::default();
        let refused = |reason: &str| [attempt(1, Kept::Refused(reason.to_owned()))];
        assert_eq!(
            next(&refused("key_missing"), &seen),
            Next::Stop(Stop::KeyMissing)
        );
        assert_eq!(
            next(&refused("key_revoked"), &seen),
            Next::Stop(Stop::KeyRevoked)
        );
        assert_eq!(next(&refused("not_newest"), &seen), ask(2, 0, None));
        assert_eq!(next(&refused("not_current"), &seen), Next::Lost);
        let recorded_then_refused = [
            attempt(1, Kept::Open { old: false }),
            attempt(1, Kept::Refused("recorded".to_owned())),
        ];
        assert_eq!(next(&recorded_then_refused, &seen), Next::Wait);
    }
}
