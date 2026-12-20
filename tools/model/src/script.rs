//! What a test scripts the provider to answer, and what it keeps of each model: the answers still
//! to give, the requests it received and the answers it holds until a test releases them.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use tokio::sync::oneshot;

/// One answer of a script: pieces of reasoning and of text, the tools chosen and the usage told,
/// or a failure; each member optional.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    /// The pieces of reasoning, each sent as one event, before any text.
    #[serde(default)]
    pub reasoning: Vec<String>,
    /// The pieces of text, each sent as one event, after the reasoning.
    #[serde(default)]
    pub text: Vec<String>,
    /// The tools chosen, after the text, each sent whole.
    #[serde(default)]
    pub choices: Vec<Choice>,
    /// The usage told at the end; a counter left out is not sent.
    #[serde(default)]
    pub usage: Usage,
    /// A failure to answer instead, with its status or the provider's input that is too long.
    #[serde(default)]
    pub fail: Option<Fail>,
    /// Closes the connection: before the first byte, or after the pieces when there are any.
    #[serde(default)]
    pub drop: bool,
    /// Sends nothing until a test releases it.
    #[serde(default)]
    pub hold: bool,
    /// Sends this many pieces, reasoning first, and holds the rest until a test releases it.
    #[serde(default)]
    pub hold_after: Option<usize>,
    /// Bytes sent as they are, in no event of the dialect, instead of the pieces: what a provider
    /// that never ends an event sends.
    #[serde(default)]
    pub raw: Option<String>,
    /// How many times `raw` is sent, once when absent.
    #[serde(default)]
    pub repeat: Option<usize>,
    /// The seconds a failure asks to wait, sent as its `Retry-After`.
    #[serde(default)]
    pub retry_after: Option<u32>,
    /// Ends the answer at the model's output limit instead of its natural end.
    #[serde(default)]
    pub max_tokens: bool,
}

impl Answer {
    /// Whether it holds anything back until a test releases it.
    #[must_use]
    pub fn holds(&self) -> bool {
        self.hold || self.hold_after.is_some()
    }
}

/// A tool the model chooses, by the name the request gave it, and the input it chooses it with.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// The tool's name, such as `add_note`.
    pub tool: String,
    /// The input, as JSON.
    #[serde(default)]
    pub input: Value,
}

/// The five counters of a call's usage, each told only when scripted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::struct_field_names,
    reason = "the script names the five counters as every provider does, each ending in tokens"
)]
pub struct Usage {
    /// Every token of input, cached ones included.
    pub input_tokens: Option<u64>,
    /// Every token of output, reasoning included.
    pub output_tokens: Option<u64>,
    /// The tokens of input read from the provider's cache.
    pub cache_read_tokens: Option<u64>,
    /// The tokens of input written to the provider's cache.
    pub cache_write_tokens: Option<u64>,
    /// The tokens of output spent reasoning.
    pub reasoning_tokens: Option<u64>,
}

/// How an answer fails: a status, answered with the provider's error, or an input too long for
/// the model, answered as the provider answers one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fail {
    /// A status from 400 to 599.
    Status(u16),
    /// The provider's answer to an input longer than the model reads.
    InputTooLong,
}

impl<'de> Deserialize<'de> for Fail {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::String(text) if text == "input_too_long" => Ok(Self::InputTooLong),
            Value::Number(number) => number
                .as_u64()
                .and_then(|status| u16::try_from(status).ok())
                .filter(|status| (400..=599).contains(status))
                .map(Self::Status)
                .ok_or_else(|| serde::de::Error::custom("a status from 400 to 599")),
            _ => Err(serde::de::Error::custom(
                "a status from 400 to 599 or \"input_too_long\"",
            )),
        }
    }
}

/// A script: the answers of one model, in order.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Script {
    /// The model's name, as each dialect carries it.
    pub model: String,
    /// Its answers, one per request.
    pub answers: Vec<Answer>,
    /// From now on, a request to the model with no answer queued waits for the next one a script
    /// queues, instead of taking the answer its own text asks for.
    #[serde(default)]
    pub wait: bool,
}

/// What a request gets: its scripted answer now, the deterministic one when nothing is scripted,
/// or, from a model that waits with nothing queued, the answer the next script queues.
pub enum Next {
    /// The answer, taken now.
    Taken(Box<Taken>),
    /// Nothing is scripted: the request is answered as its own text asks.
    Unscripted,
    /// Receives the answer once a script queues it.
    Waits(oneshot::Receiver<Answer>),
}

/// A request as received: its method, its path with the query, its headers in order with names
/// in lowercase, and its body as text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Received {
    /// Its method, such as `POST`.
    pub method: String,
    /// Its path, with the query when it has one.
    pub path: String,
    /// Each header as `[name, value]`, in the order received, repeats kept.
    pub headers: Vec<(String, String)>,
    /// Its body, as text.
    pub body: String,
}

/// The answer a request gets, and, when it holds something back, what releases it.
pub struct Taken {
    /// The answer.
    pub answer: Answer,
    /// Fires once a test releases it; present only when it holds something back.
    pub release: Option<oneshot::Receiver<()>>,
}

/// What the provider keeps of each model, for the life of the process.
#[derive(Default)]
pub struct Models {
    models: Mutex<HashMap<String, Model>>,
}

#[derive(Default)]
struct Model {
    answers: VecDeque<Answer>,
    received: Vec<Received>,
    held: Vec<oneshot::Sender<()>>,
    waits: bool,
    waiting: VecDeque<oneshot::Sender<Answer>>,
}

impl Model {
    /// Gives `answer` to the oldest request that waits for one, or queues it when none does; a
    /// request whose connection closed while it waited takes nothing.
    fn give(&mut self, mut answer: Answer) {
        while let Some(waiting) = self.waiting.pop_front() {
            match waiting.send(answer) {
                Ok(()) => return,
                Err(unsent) => answer = unsent,
            }
        }
        self.answers.push_back(answer);
    }

    /// The answer to give now, held from this moment when it holds something back.
    fn take(&mut self, answer: Answer) -> Taken {
        let release = answer.holds().then(|| {
            let (sender, receiver) = oneshot::channel();
            self.held.push(sender);
            receiver
        });
        Taken { answer, release }
    }
}

impl Models {
    /// Queues `script`'s answers after those `model` still has, each first to a request that
    /// waits for one, oldest first; and makes the model wait from now on when it says so.
    pub fn script(&self, script: Script) {
        self.with(&script.model, |model| {
            model.waits |= script.wait;
            for answer in script.answers {
                model.give(answer);
            }
        });
    }

    /// Records `request` for `model` and takes its next answer, none when its script ran out, or
    /// waits for the next one when the model waits; an answer that holds something back is held
    /// from the moment it is taken.
    pub fn receive(&self, model: &str, request: Received) -> Next {
        self.with(model, |kept| {
            kept.received.push(request);
            if let Some(answer) = kept.answers.pop_front() {
                return Next::Taken(Box::new(kept.take(answer)));
            }
            if kept.waits {
                let (sender, receiver) = oneshot::channel();
                kept.waiting.push_back(sender);
                return Next::Waits(receiver);
            }
            Next::Unscripted
        })
    }

    /// Takes `answer`, which a request of `model` waited for.
    pub fn taken(&self, model: &str, answer: Answer) -> Taken {
        self.with(model, |kept| kept.take(answer))
    }

    /// Releases every answer `model` holds; whether it held any.
    pub fn release(&self, model: &str) -> bool {
        let held = self.with(model, |kept| std::mem::take(&mut kept.held));
        let released = !held.is_empty();
        for sender in held {
            // A request whose connection already closed has nobody to release.
            let _ = sender.send(());
        }
        released
    }

    /// The requests `model` received, in order.
    pub fn received(&self, model: &str) -> Vec<Received> {
        self.with(model, |kept| kept.received.clone())
    }

    fn with<T>(&self, model: &str, act: impl FnOnce(&mut Model) -> T) -> T {
        let mut models = self.models.lock().unwrap_or_else(PoisonError::into_inner);
        act(models.entry(model.to_owned()).or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::{Answer, Fail, Models, Next, Received, Script, Taken};

    fn request(body: &str) -> Received {
        Received {
            method: "POST".to_owned(),
            path: "/v1/messages".to_owned(),
            headers: vec![("host".to_owned(), "model".to_owned())],
            body: body.to_owned(),
        }
    }

    /// What `model` gives `request` now; a test of a model that waits for its answer, or that has
    /// none scripted, fails.
    fn taken(models: &Models, model: &str, request: Received) -> Taken {
        match models.receive(model, request) {
            Next::Taken(taken) => *taken,
            Next::Waits(_) => panic!("the request waits"),
            Next::Unscripted => panic!("nothing is scripted"),
        }
    }

    fn script(model: &str, answers: &serde_json::Value) -> Script {
        serde_json::from_value(serde_json::json!({"model": model, "answers": answers})).unwrap()
    }

    #[test]
    fn each_request_takes_the_next_answer_and_then_none() {
        let models = Models::default();
        models.script(script(
            "m",
            &serde_json::json!([{"text": ["a"]}, {"text": ["b"]}]),
        ));
        let texts: Vec<Vec<String>> = (0..2)
            .map(|_| taken(&models, "m", request("{}")).answer.text)
            .collect();
        assert_eq!(texts, [vec!["a"], vec!["b"]]);
        assert!(matches!(
            models.receive("m", request("{}")),
            Next::Unscripted
        ));
        assert!(matches!(
            models.receive("other", request("{}")),
            Next::Unscripted
        ));
        assert_eq!(models.received("m").len(), 3);
        assert_eq!(models.received("other")[0], request("{}"));
        assert_eq!(models.received("none"), []);
    }

    #[test]
    fn a_held_answer_is_released_once_and_still_taken() {
        let models = Models::default();
        models.script(script(
            "m",
            &serde_json::json!([{"hold": true}, {"hold_after": 1, "text": ["a", "b"]}, {}]),
        ));
        assert!(!models.release("m"));
        let mut first = taken(&models, "m", request("1")).release.unwrap();
        let mut second = taken(&models, "m", request("2")).release.unwrap();
        assert!(taken(&models, "m", request("3")).release.is_none());
        assert!(first.try_recv().is_err());
        assert!(models.release("m"));
        assert!(first.try_recv().is_ok());
        assert!(second.try_recv().is_ok());
        assert!(!models.release("m"));
    }

    #[test]
    fn a_failure_is_a_status_or_an_input_too_long() {
        let read = |fail: serde_json::Value| {
            serde_json::from_value::<Answer>(serde_json::json!({ "fail": fail })).map(|a| a.fail)
        };
        assert_eq!(
            read(serde_json::json!(503)).unwrap(),
            Some(Fail::Status(503))
        );
        assert_eq!(
            read(serde_json::json!(401)).unwrap(),
            Some(Fail::Status(401))
        );
        assert_eq!(
            read(serde_json::json!("input_too_long")).unwrap(),
            Some(Fail::InputTooLong)
        );
        assert_eq!(read(serde_json::json!(null)).unwrap(), None);
        for wrong in [
            serde_json::json!(200),
            serde_json::json!(600),
            serde_json::json!("503"),
        ] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn an_answer_with_an_unknown_member_is_refused() {
        for wrong in [
            serde_json::json!({"texts": ["a"]}),
            serde_json::json!({"retry-after": 2}),
            serde_json::json!({"stop_reason": "max_tokens"}),
        ] {
            assert!(
                serde_json::from_value::<Answer>(wrong.clone()).is_err(),
                "{wrong}"
            );
        }
        let read: Answer = serde_json::from_value(
            serde_json::json!({"fail": 429, "retry_after": 2, "max_tokens": true}),
        )
        .unwrap();
        assert_eq!((read.retry_after, read.max_tokens), (Some(2), true));
    }

    /// A model scripted with `wait` gives a request with nothing queued the answer the next script
    /// queues, and only that one; without `wait`, none.
    #[test]
    fn a_waiting_model_answers_with_the_next_scripted_answer() {
        let models = Models::default();
        let wait = |answers: serde_json::Value| {
            serde_json::from_value::<Script>(
                serde_json::json!({"model": "m", "answers": answers, "wait": true}),
            )
            .unwrap()
        };
        models.script(wait(serde_json::json!([])));
        let Next::Waits(mut first) = models.receive("m", request("1")) else {
            panic!("the request took an answer");
        };
        let Next::Waits(gone) = models.receive("m", request("2")) else {
            panic!("the request took an answer");
        };
        drop(gone);
        assert!(first.try_recv().is_err());
        models.script(script(
            "m",
            &serde_json::json!([{"text": ["id-7"]}, {"text": ["b"]}]),
        ));
        assert_eq!(first.try_recv().unwrap().text, ["id-7"]);
        assert_eq!(taken(&models, "m", request("3")).answer.text, ["b"]);
        assert!(matches!(models.receive("m", request("4")), Next::Waits(_)));
        assert!(matches!(
            models.receive("other", request("5")),
            Next::Unscripted
        ));
        assert_eq!(models.received("m").len(), 4);
    }
}
