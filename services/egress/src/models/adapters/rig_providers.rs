//! Each provider's API through rig, behind the module's own types: nothing of rig leaves the
//! `rig_*` adapters, so a release of rig that breaks compatibility changes only them. Only two
//! kinds are spoken, chosen by the provider's kind and never its name: `anthropic`, Anthropic's
//! Messages API, and `openai`, `OpenAI`'s Responses API. Every provider of a kind is reached at that
//! kind's one address, each with its own key.
//!
//! Decision: rig keeps the key as a plain `String` for the call, which is not wiped when dropped,
//! so the key stays in freed memory after the call until something overwrites it; rig's client is
//! built for the call and dropped with it. Accepted risk: whoever dumps egress's memory may find
//! the keys of recent calls; that same attacker already reads every connector's credential egress
//! holds the same way.

use std::time::Duration;

use futures_util::StreamExt as _;
use link::{ClientError, Link, StreamLimits};
use rig_core::ProviderError;
use rig_core::completion::{AssistantContent, CompletionRequest, FinishReason};
use rig_core::providers::anthropic::AnthropicConfig;
use rig_core::providers::openai::OpenAIConfig;
use rig_core::streaming::{CompletionStream, Item, StreamEvent};

use super::super::domain::{
    Ended, FailureCode, Finish, ModelFailure, ProviderKind, Said, Usage, failure,
};
use super::super::ports::{Asking, Listener, Providers};
use super::addresses::Addresses;
use super::rig_conversation::{chosen, request};
use super::rig_failures::failed;
use super::rig_replay::kept;
use super::rig_transport::Leaving;

/// The most an answer carries on the wire, in bytes.
pub const ANSWER_BYTES: usize = 16 * 1024 * 1024;
/// The longest an answer may take on the wire, from sending the call.
pub const ANSWER_TOTAL: Duration = Duration::from_secs(600);
/// The longest a provider may send nothing, before its first byte or between two: minutes, since a
/// model that reasons may stay silent long before it writes.
pub const ANSWER_SILENCE: Duration = Duration::from_secs(120);
/// The limits of every answer outside tests.
pub const ANSWER_LIMITS: StreamLimits = StreamLimits {
    bytes: ANSWER_BYTES,
    total: ANSWER_TOTAL,
    silence: ANSWER_SILENCE,
};

/// One kind's address, as a client of that base URL alone and the base rig writes paths under.
struct Reached {
    link: Link,
    base: String,
}

/// [`Providers`] through rig, each kind at its address, each answer within `limits`.
pub struct RigProviders {
    anthropic: Option<Reached>,
    openai: Option<Reached>,
    limits: StreamLimits,
}

impl RigProviders {
    /// The providers of each kind `addresses` reaches, each answer within `limits`.
    ///
    /// # Errors
    ///
    /// When an address is not an http or https URL, or TLS cannot be set up.
    pub fn new(addresses: &Addresses, limits: StreamLimits) -> Result<Self, ClientError> {
        let reached = |kind| {
            addresses
                .of(kind)
                .map(|base| {
                    Ok::<_, ClientError>(Reached {
                        link: Link::new(base)?,
                        base: base.to_owned(),
                    })
                })
                .transpose()
        };
        Ok(Self {
            anthropic: reached(ProviderKind::Anthropic)?,
            openai: reached(ProviderKind::Openai)?,
            limits,
        })
    }

    fn reached(&self, kind: ProviderKind) -> Option<&Reached> {
        match kind {
            ProviderKind::Anthropic => self.anthropic.as_ref(),
            ProviderKind::Openai => self.openai.as_ref(),
        }
    }

    /// The stream of the provider's answer to `request`, unsent until it is first read.
    #[expect(
        clippy::result_large_err,
        reason = "rig's own error, mapped to a failure by its only caller"
    )]
    fn stream(
        &self,
        asking: &Asking<'_>,
        reached: &Reached,
        request: CompletionRequest,
    ) -> Result<CompletionStream, ProviderError> {
        let leaving = Leaving {
            link: reached.link.clone(),
            limits: self.limits,
        };
        // The key leaves its `Key` only here, for rig's client of this call.
        let key = asking.key.reveal().to_owned();
        let silence = Some(self.limits.silence);
        match asking.kind {
            ProviderKind::Anthropic => AnthropicConfig::new(key)
                .with_base_url(&reached.base)
                .connect(leaving)
                .completion(asking.model)
                .with_idle_timeout(silence)
                .stream(request),
            ProviderKind::Openai => OpenAIConfig::new(key)
                .with_base_url(reached.base.clone())
                .connect(leaving)
                .responses(asking.model)
                .with_idle_timeout(silence)
                .stream(request),
        }
    }
}

impl Providers for RigProviders {
    fn reaches(&self, kind: ProviderKind) -> bool {
        self.reached(kind).is_some()
    }

    async fn complete<'a>(
        &'a self,
        asking: Asking<'a>,
        listener: &'a dyn Listener,
    ) -> Result<Ended, ModelFailure> {
        let kind = asking.kind;
        let reached = self
            .reached(kind)
            .ok_or(failure(FailureCode::ProviderUnavailable))?;
        let asked = request(asking.call).ok_or(failure(FailureCode::ProviderRefused))?;
        let mut stream = self
            .stream(&asking, reached, asked)
            .map_err(|error| failed(&error, kind))?;
        while let Some(item) = stream.next().await {
            // A tool's input arrives in pieces, and the choice is whole only at its end; the
            // model's reasoning is never told.
            match item.map_err(|error| failed(&error, kind))? {
                Item::Event(StreamEvent::Text { text, .. }) => listener.said(Said::Text(text)),
                Item::Event(StreamEvent::End {
                    content: AssistantContent::ToolCall(call),
                    ..
                }) => listener.said(Said::Choice(chosen(&call))),
                _ => {}
            }
        }
        let response = stream
            .finish()
            .await
            .map_err(|error| failed(&error, kind))?;
        let usage = &response.usage;
        let count =
            |tokens: Option<u64>| tokens.map(|tokens| u32::try_from(tokens).unwrap_or(u32::MAX));
        Ok(Ended {
            replay: kept(response.message()),
            finish: finish(response.finish_reason().as_ref()),
            usage: Usage {
                input_tokens: count(usage.input_tokens),
                output_tokens: count(usage.output_tokens),
                cached_input_tokens: count(usage.cached_input_tokens),
                cache_creation_input_tokens: count(usage.cache_creation_input_tokens),
                reasoning_tokens: count(usage.reasoning_tokens),
            },
        })
    }
}

/// Why the answer ended, as rig read it from the provider; another reason when it read none.
fn finish(reason: Option<&FinishReason>) -> Finish {
    match reason {
        Some(FinishReason::Stop) => Finish::Stop,
        Some(FinishReason::ToolCalls) => Finish::ToolCalls,
        Some(FinishReason::Length) => Finish::OutputLimit,
        _ => Finish::Other,
    }
}
