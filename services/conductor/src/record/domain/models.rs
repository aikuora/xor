//! Model calls' rules, without I/O: a model call's session step, which call may leave, and what of
//! its answer the record keeps as content.

use protocol::{ModelAnswer, ModelProvider};
use serde_json::json;

use crate::governance::Standing;
use crate::ids::{AgentSessionId, RevocationId};

/// The longest `egress` reads a model's answer, in seconds, unless its operator shortens it.
pub const MODEL_CALL_SECONDS: u32 = 600;
/// The most digits of each number of a session step.
const STEP_DIGITS: usize = 9;

/// How long `egress` reads a model's answer, in seconds, as its operator set it: positive and at
/// most `MODEL_CALL_SECONDS`, which it is unless shortened, as a test that waits for a lost call
/// does. `conductor` must be given the same as `egress`, so it never takes a call for lost while
/// `egress` may still post its outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelCallTime(u32);

impl ModelCallTime {
    /// `seconds`, only when positive and at most `MODEL_CALL_SECONDS`.
    pub fn new(seconds: u32) -> Option<Self> {
        (1..=MODEL_CALL_SECONDS)
            .contains(&seconds)
            .then_some(Self(seconds))
    }

    pub fn seconds(self) -> u32 {
        self.0
    }
}

impl Default for ModelCallTime {
    fn default() -> Self {
        Self(MODEL_CALL_SECONDS)
    }
}

/// A model call's session step, `t<turn>/a<answer>/<attempt>`, each number of 1 to 9 digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionStep(String);

impl SessionStep {
    /// The session step `text` names, only in a model call's form.
    pub fn model(text: &str) -> Option<Self> {
        let mut parts = text.split('/');
        let mut numbered = |prefix: &str| {
            parts
                .next()
                .and_then(|part| part.strip_prefix(prefix))
                .is_some_and(is_number)
        };
        let formed = numbered("t") && numbered("a") && numbered("");
        (formed && parts.next().is_none()).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn is_number(text: &str) -> bool {
    (1..=STEP_DIGITS).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// A model call, as its entries name it: the session and session step it answers, the agent, the
/// provider by its declared name and kind, and the model's id at that provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelCall {
    pub session: AgentSessionId,
    pub step: SessionStep,
    pub agent: String,
    pub provider: ModelProvider,
    pub model: String,
}

/// What the record found about a model call it is asked to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observed {
    /// The model step under way in a running turn of the session, with the agent it asks.
    pub current: Option<(SessionStep, String)>,
    /// The provider and the model's id the newest version's agent runs on.
    pub newest: Option<(ModelProvider, String)>,
    /// Where the provider's key stands for its name and kind.
    pub key: Standing,
    /// Whether a model call of the session step is recorded already.
    pub recorded: bool,
}

/// Why a model call may not leave.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModelRefusal {
    #[error("the session step is not the current model step of a running turn of the session")]
    NotCurrent,
    #[error("the provider and model are not the newest version's for the agent")]
    NotNewest,
    #[error("no key of the provider is live for its name and kind")]
    KeyMissing,
    #[error("the provider's key for its name and kind was revoked")]
    KeyRevoked(RevocationId),
    #[error("a model call of the session step is recorded already")]
    Recorded,
}

impl ModelRefusal {
    /// The outcome the refusal's entry keeps.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NotCurrent => "not_current",
            Self::NotNewest => "not_newest",
            Self::KeyMissing => "key_missing",
            Self::KeyRevoked(_) => "key_revoked",
            Self::Recorded => "recorded",
        }
    }

    /// The revocation that refused the call, when one did.
    pub fn revocation(&self) -> Option<&RevocationId> {
        match self {
            Self::KeyRevoked(revocation) => Some(revocation),
            _ => None,
        }
    }
}

/// A model call may leave only as the current model step of a running turn of its session, for
/// the agent that turn asks, on the provider and model the newest version gives that agent, with
/// a key live for the provider's name and kind, and once per session step.
pub fn judge_model_call(call: &ModelCall, observed: &Observed) -> Result<(), ModelRefusal> {
    let current = observed
        .current
        .as_ref()
        .is_some_and(|(step, agent)| *step == call.step && *agent == call.agent);
    if !current {
        return Err(ModelRefusal::NotCurrent);
    }
    let newest = observed
        .newest
        .as_ref()
        .is_some_and(|(provider, model)| *provider == call.provider && *model == call.model);
    if !newest {
        return Err(ModelRefusal::NotNewest);
    }
    match &observed.key {
        Standing::Applies => {}
        Standing::Revoked(revocation) => return Err(ModelRefusal::KeyRevoked(revocation.clone())),
        Standing::Missing => return Err(ModelRefusal::KeyMissing),
    }
    if observed.recorded {
        return Err(ModelRefusal::Recorded);
    }
    Ok(())
}

/// What of an answer the record keeps as erasable content: its text, the tools the model chose and
/// what its provider needs back of it. Why it ended is kept on the entry, and what it consumed is
/// metered apart.
pub fn answer_content(answer: &ModelAnswer) -> String {
    json!({"text": answer.text, "choices": answer.choices, "replay": answer.replay}).to_string()
}

#[cfg(test)]
mod tests {
    use protocol::{Finish, ProviderKind, Usage};

    use super::*;

    fn provider() -> ModelProvider {
        ModelProvider {
            name: "anthropic".to_owned(),
            kind: ProviderKind::Anthropic,
        }
    }

    fn call() -> ModelCall {
        ModelCall {
            session: AgentSessionId::parse("2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f").unwrap(),
            step: SessionStep::model("t1/a2/3").unwrap(),
            agent: "assistant".to_owned(),
            provider: provider(),
            model: "claude-sonnet-4-5".to_owned(),
        }
    }

    fn allowed() -> Observed {
        Observed {
            current: Some((
                SessionStep::model("t1/a2/3").unwrap(),
                "assistant".to_owned(),
            )),
            newest: Some((provider(), "claude-sonnet-4-5".to_owned())),
            key: Standing::Applies,
            recorded: false,
        }
    }

    #[test]
    fn a_session_step_of_a_model_call_is_its_turn_answer_and_attempt() {
        for formed in ["t1/a1/1", "t123456789/a2/3"] {
            assert_eq!(SessionStep::model(formed).unwrap().as_str(), formed);
        }
        for malformed in [
            "",
            "t1/a1",
            "t1/a1/1/1",
            "t1/a1/c1",
            "1/a1/1",
            "t/a1/1",
            "t1/a1/-1",
            "t1234567890/a1/1",
            "t1/a1/1 ",
        ] {
            assert!(SessionStep::model(malformed).is_none(), "{malformed}");
        }
    }

    /// What judging the call answers once `change` changed what was observed.
    fn judged(change: impl FnOnce(&mut Observed)) -> Result<(), ModelRefusal> {
        let mut observed = allowed();
        change(&mut observed);
        judge_model_call(&call(), &observed)
    }

    fn step(step: &str, agent: &str) -> (SessionStep, String) {
        (SessionStep::model(step).unwrap(), agent.to_owned())
    }

    #[test]
    fn a_model_call_leaves_only_as_the_current_step_on_the_newest_model() {
        assert_eq!(judged(|_| {}), Ok(()));
        let other_kind = ModelProvider {
            kind: ProviderKind::Openai,
            ..provider()
        };
        let not_current = Err(ModelRefusal::NotCurrent);
        assert_eq!(judged(|seen| seen.current = None), not_current);
        assert_eq!(
            judged(|seen| seen.current = Some(step("t1/a2/4", "assistant"))),
            not_current
        );
        assert_eq!(
            judged(|seen| seen.current = Some(step("t1/a2/3", "other"))),
            not_current
        );
        let not_newest = Err(ModelRefusal::NotNewest);
        assert_eq!(judged(|seen| seen.newest = None), not_newest);
        let other = Some((other_kind, "claude-sonnet-4-5".to_owned()));
        assert_eq!(judged(|seen| seen.newest = other), not_newest);
        let opus = Some((provider(), "claude-opus-4-1".to_owned()));
        assert_eq!(judged(|seen| seen.newest = opus), not_newest);
    }

    #[test]
    fn a_model_call_leaves_only_with_a_live_key_and_once_per_step() {
        let grant = crate::ids::GrantId::parse("4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d").unwrap();
        let revocation = RevocationId::from(grant);
        assert_eq!(
            judged(|seen| seen.key = Standing::Missing),
            Err(ModelRefusal::KeyMissing)
        );
        let revoked = Standing::Revoked(revocation.clone());
        assert_eq!(
            judged(|seen| seen.key = revoked),
            Err(ModelRefusal::KeyRevoked(revocation))
        );
        assert_eq!(
            judged(|seen| seen.recorded = true),
            Err(ModelRefusal::Recorded)
        );
    }

    #[test]
    fn an_answers_content_keeps_neither_its_usage_nor_why_it_ended() {
        let answer = ModelAnswer {
            text: "done".to_owned(),
            choices: Vec::new(),
            replay: json!({"blocks": []}),
            finish: Finish::Stop,
            usage: Usage {
                input_tokens: Some(7),
                ..Usage::default()
            },
        };
        let content: serde_json::Value = serde_json::from_str(&answer_content(&answer)).unwrap();
        assert_eq!(
            content,
            json!({"text": "done", "choices": [], "replay": {"blocks": []}})
        );
    }
}
