//! `egress`'s model calls, reached only at the base URL the operator configures: each call sent as
//! JSON, its answer read one JSON line at a time as it is written.

use std::time::Duration;

use axum::http::HeaderValue;
use axum::http::header::CONTENT_TYPE;
use link::{HeaderMap, Link, StreamLimits, StreamRequest, Streamed};
use protocol::{ModelCallRequest, ModelClaims, ModelLine, RequestPurpose};

use crate::ids::ProjectId;
use crate::record::{ModelCallTime, model_call_limit};
use crate::requests::Requests;

use super::super::ports::{AskError, Lines, Models};

const PATH: &str = "/v1/models/calls";
/// The most bytes of one answer, every line of it.
const ANSWER_MAX_BYTES: usize = 32 * 1024 * 1024;
/// The longest `egress` is silent before its head or between two pieces: it holds a piece back
/// only while a form of a key may run across it, and a model thinks before it writes.
const SILENCE: Duration = Duration::from_secs(150);

/// `egress`'s model calls at `base`, each answer read for as long as `egress` may take on it.
#[derive(Clone)]
pub struct EgressModels {
    link: Link,
    time: ModelCallTime,
    requests: Requests,
}

impl EgressModels {
    /// `egress`'s model calls through `client`, where it reads each answer for `time`, each asked
    /// with a request signed by `requests`.
    pub fn new(client: Link, time: ModelCallTime, requests: Requests) -> Self {
        Self {
            link: client.with_answer_limit(ANSWER_MAX_BYTES),
            time,
            requests,
        }
    }

    /// How long `egress` reads each answer, as its operator set it.
    pub fn time(&self) -> ModelCallTime {
        self.time
    }
}

/// An answer's lines as `egress` writes them; a line that is not one ends it, as a broken answer.
pub struct EgressLines {
    streamed: Streamed,
    buffer: Vec<u8>,
    ended: bool,
}

impl EgressLines {
    /// The whole lines in the buffer, taken out of it; `None` once one is not a line.
    fn whole(&mut self) -> Option<Vec<ModelLine>> {
        let mut lines = Vec::new();
        while let Some(end) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            lines.push(serde_json::from_slice(&line).ok()?);
        }
        Some(lines)
    }
}

impl Lines for EgressLines {
    async fn next(&mut self) -> Option<Vec<ModelLine>> {
        while !self.ended {
            let Ok(Some(piece)) = self.streamed.next().await else {
                self.ended = true;
                break;
            };
            self.buffer.extend_from_slice(&piece);
            match self.whole() {
                Some(lines) if lines.is_empty() => {}
                Some(lines) => return Some(lines),
                None => self.ended = true,
            }
        }
        None
    }
}

impl Models for EgressModels {
    type Lines = EgressLines;

    fn outcome_seconds(&self) -> u32 {
        model_call_limit(self.time)
    }

    fn sign(&self, project: &ProjectId, claims: ModelClaims) -> Result<String, AskError> {
        self.requests
            .sign(project, RequestPurpose::Model(claims))
            .map_err(|_| AskError::Unavailable)
    }

    async fn ask(&self, request: &ModelCallRequest) -> Result<EgressLines, AskError> {
        let body = serde_json::to_vec(request).map_err(|_| AskError::Invalid)?;
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let sent = StreamRequest {
            method: "POST",
            path: PATH,
            headers,
            body,
        };
        let limits = StreamLimits {
            bytes: ANSWER_MAX_BYTES,
            total: Duration::from_secs(u64::from(self.outcome_seconds())),
            silence: SILENCE,
        };
        let streamed = self
            .link
            .send_streaming(sent, limits)
            .await
            .map_err(|_| AskError::Unavailable)?;
        match streamed.status {
            200 => Ok(EgressLines {
                streamed,
                buffer: Vec::new(),
                ended: false,
            }),
            400 => Err(AskError::Invalid),
            404 => Err(AskError::NoAddress),
            409 => Err(AskError::Refused),
            413 => Err(AskError::TooLarge),
            _ => Err(AskError::Unavailable),
        }
    }
}
