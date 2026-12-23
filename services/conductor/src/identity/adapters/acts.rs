//! The platform API's routes for admin acts: one is asked for first, about what it names, and
//! answered with the sign-in to make for it, then performed once by the same session with its
//! payload, which performs its effect.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State, rejection::BytesRejection};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use protocol::{ModelProvider, Sealed};

use crate::http::{
    PlatformError, Reason, internal, platform_error, platform_refusal, vault_status,
};
use crate::ids::{ActId, VersionId};
use crate::platform::Platform;
use crate::tenancy;

use super::super::application::{PerformRefusal, ask, perform};
use super::super::domain::{Act, ActKind, ActRefusal, Target};
use super::super::ports::EffectRefusal;
use super::answers::{console_admin, ports, start_refusal, started};

fn kinds() -> utoipa::openapi::schema::Object {
    protocol::one_of(&ActKind::ALL.map(ActKind::as_str))
}

fn performed() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["performed"])
}

fn purposes() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["connector", "model"])
}

/// An app of a trusted provider: its issuer, and its client id there, written as a trusted
/// provider's.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = AppName, examples(json!({
    "issuer": "https://accounts.acme.example", "client_id": "notes-web"
})))]
pub struct AppNameBody {
    #[schema(min_length = 1, max_length = 255)]
    pub issuer: String,
    #[schema(min_length = 1, max_length = 255, pattern = r"^[^\s\x00-\x1f\x7f]+$")]
    pub client_id: String,
}

/// An act to ask for, with what it is about: approving a version's changes names the version and
/// its manifest's hash as shown, entering or revoking a connector's credential names the connector,
/// entering or revoking a model provider's key names the purpose `model` and the provider's name
/// and kind, and adding or removing an app names it. Any other field, an issuer among them, is
/// ignored: its sign-in is always made at the issuer the session's person signed in through.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ActRequest, examples(
    json!({"kind": "enter_credential", "connector": "notes"}),
    json!({
        "kind": "enter_credential",
        "purpose": "model",
        "provider": {"name": "anthropic", "kind": "anthropic"}
    }),
    json!({
        "kind": "approve_changes",
        "version_id": "6f1d2c3b-4a5e-4f60-8172-93a4b5c6d7e8",
        "manifest_hash": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
    }),
    json!({
        "kind": "add_app",
        "app": {"issuer": "https://accounts.acme.example", "client_id": "notes-web"}
    })
))]
pub struct ActRequestBody {
    #[schema(schema_with = kinds)]
    pub kind: String,
    /// The version whose changes `approve_changes` approves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub version_id: Option<String>,
    /// That version's manifest's `sha256`, in lowercase hexadecimal, as the console showed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub manifest_hash: Option<String>,
    /// The connector whose credential `enter_credential` enters or `revoke_credential` revokes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(pattern = "^[a-z][a-z0-9_]{0,63}$")]
    pub connector: Option<String>,
    /// What the credential is for: a connector's, the default, or a model provider's key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(schema_with = purposes)]
    pub purpose: Option<String>,
    /// The declared model provider whose key `enter_credential` enters for its kind, or
    /// `revoke_credential` revokes, with the purpose `model`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<ModelProvider>,
    /// The app `add_app` adds or `remove_app` removes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<AppNameBody>,
}

impl ActRequestBody {
    /// The act asked for, when its kind and what it names fit.
    fn act(&self) -> Option<Act> {
        let kind = ActKind::parse(&self.kind)?;
        kind.about(self.target()?)
    }

    /// What it names: a version with its hash, a connector, a model provider with the purpose
    /// `model`, or an app, and nothing else beside it.
    fn target(&self) -> Option<Target> {
        let version = (&self.version_id, &self.manifest_hash);
        if let Some(app) = &self.app {
            let alone = matches!(
                (version, &self.connector, &self.purpose, &self.provider),
                ((None, None), None, None, None)
            );
            return (alone && tenancy::is_app(&app.issuer, &app.client_id)).then(|| Target::App {
                issuer: app.issuer.clone(),
                client_id: app.client_id.clone(),
            });
        }
        match (
            version,
            &self.connector,
            self.purpose.as_deref(),
            &self.provider,
        ) {
            ((Some(version), Some(hash)), None, None, None) => {
                Target::version(VersionId::parse(version).ok()?, hash)
            }
            ((None, None), Some(connector), None | Some("connector"), None) => {
                Target::connector(connector)
            }
            ((None, None), None, Some("model"), Some(provider)) => {
                Target::model_provider(&provider.name, provider.kind)
            }
            _ => None,
        }
    }
}

/// What performing an act carries: the sealed credential for `enter_credential`, and nothing for
/// any other act.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ActPayload, examples(json!({}), json!({"sealed": {
    "format": 1,
    "key": "00000000-0000-4000-8000-000000000001",
    "ticket": "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b",
    "enc": "ZIScMTQ3ByCSFmZU51a5DQMpelsVPXzP9nAVK3zW6ts",
    "ciphertext": "36_qrdYi1t-s3hkVQmXJw8WBR5e28Ac4KcVDkkk-Mlzmug"
}})))]
pub struct PayloadBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(schema_with = sealed_format)]
    pub sealed: Option<Sealed>,
}

/// The published sealed credential format, which the payload refers to instead of copying.
fn sealed_format() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
    <Sealed as utoipa::PartialSchema>::schema()
}

/// An act just asked for, with the sign-in to make for it; entering a credential carries the
/// ticket the sealed credential must name, and the project's public key to seal it for, with its
/// id. The answer also sets the sign-in cookie.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Act, examples(
    json!({
        "id": "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40",
        "kind": "enter_credential",
        "ticket": "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b",
        "key": "00000000-0000-4000-8000-000000000001",
        "public_key": "Hq0b6M6eN0UOm3S5Gm5xP3yE0y3Q4bFq9mZ8wK1c2Dk",
        "authorization_url": "https://accounts.acme.example/authorize?response_type=code&prompt=login&max_age=0"
    }),
    json!({
        "id": "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40",
        "kind": "revoke_credential",
        "ticket": null,
        "key": null,
        "public_key": null,
        "authorization_url": "https://accounts.acme.example/authorize?response_type=code&prompt=login&max_age=0"
    })
))]
pub struct ActBody {
    #[schema(format = "uuid")]
    pub id: String,
    #[schema(schema_with = kinds)]
    pub kind: String,
    #[schema(required = true, format = "uuid")]
    pub ticket: Option<String>,
    /// The id of the project's public key, which the sealed credential names.
    #[schema(required = true, format = "uuid")]
    pub key: Option<String>,
    /// The project's X25519 public key, unpadded base64url, to seal the credential for.
    #[schema(required = true)]
    pub public_key: Option<String>,
    #[schema(format = "uri")]
    pub authorization_url: String,
}

/// An act, once performed; revoking a credential names its revocation, whose state the console
/// follows, and adding an app carries the secret it was given.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = PerformedAct, examples(
    json!({
        "id": "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40",
        "kind": "revoke_credential",
        "state": "performed",
        "revocation_id": "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d"
    }),
    json!({
        "id": "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40",
        "kind": "add_app",
        "state": "performed",
        "revocation_id": null,
        "secret": "11111111-2222-4333-8444-555555555555"
    })
))]
pub struct PerformedBody {
    #[schema(format = "uuid")]
    pub id: String,
    #[schema(schema_with = kinds)]
    pub kind: String,
    #[schema(schema_with = performed)]
    pub state: String,
    #[schema(required = true, format = "uuid")]
    pub revocation_id: Option<String>,
    /// The app's secret, which it authenticates with at the token exchange: only when `add_app`
    /// was performed, and only now, since only its SHA-256 is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(ask_handler))
        .routes(routes!(perform_handler))
}

/// Asks for an act, answered with the sign-in to make for it at the session person's provider,
/// which asks them to authenticate again now.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/acts",
    operation_id = "askAct",
    security(("session" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    request_body = ActRequestBody,
    responses(
        (status = 201, description = "Asked: sign in again for it.", body = ActBody,
            headers(("Set-Cookie" = String, description = "`__Host-xor_sign_in`, for 10 minutes."))),
        (status = 400, description = "Not one such request.", body = PlatformError),
        (status = 401, description = "No session of this project's console.", body = PlatformError),
        (status = 403, description = "Not from the platform's own console, or the session's person is not a project admin.", body = PlatformError),
        (status = 415, description = "The body is not JSON.", body = PlatformError),
        (status = 502, description = "The session person's provider, or for entering a credential the credential store, cannot be reached now.", body = PlatformError),
    ),
)]
async fn ask_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let (admin, asked) =
        match console_admin::<ActRequestBody>(&platform, &headers, &project, body).await {
            Ok(found) => found,
            Err(refused) => return refused,
        };
    let Some(act) = asked.act() else {
        return platform_error(
            StatusCode::BAD_REQUEST,
            "no such kind of act, or not what it is about",
        );
    };
    match ask(
        (&ports(&platform), &platform),
        &platform.console,
        &admin,
        &act,
    )
    .await
    {
        Ok(asked) => {
            let body = Json(ActBody {
                id: asked.act.id.to_string(),
                kind: asked.act.act.kind.as_str().to_owned(),
                ticket: asked.act.ticket,
                key: asked.key.as_ref().map(|key| key.key.clone()),
                public_key: asked.key.map(|key| key.public_key),
                authorization_url: asked.started.authorization_url,
            });
            started(&asked.started.cookie, StatusCode::CREATED, body)
        }
        Err(refusal) => start_refusal(&refusal),
    }
}

/// Performs an act of this session, once, within 5 minutes of the sign-in made for it.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/acts/{act_id}/perform",
    operation_id = "performAct",
    security(("session" = [])),
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("act_id" = String, Path, format = "uuid"),
    ),
    request_body = PayloadBody,
    responses(
        (status = 200, description = "Performed, with its effect.", body = PerformedBody),
        (status = 400, description = "Not one such request, or not the act's payload: entering a credential carries exactly one sealed credential, of the format, and no other act carries one.", body = PlatformError),
        (status = 401, description = "No session of this project.", body = PlatformError),
        (status = 403, description = "Not from the platform's own console, not a project admin, or without a sign-in made for the act after it was asked for in the last 5 minutes.", body = PlatformError),
        (status = 404, description = "No such act of this session; for revoking, the connector or the model provider has no live credential; for adding an app, the project does not trust its issuer; for removing one, the project does not list it.", body = PlatformError),
        (status = 409, description = "The act was already performed, the version is no longer the newest or its manifest is not the one shown, the sealed credential names another ticket or one already spent, or the app added is listed already by a project at that issuer, this one or another, or is this project's own platform client there.", body = PlatformError),
        (status = 413, description = "The sealed credential is larger than the format allows.", body = PlatformError),
        (status = 415, description = "The body is not JSON.", body = PlatformError),
        (status = 422, description = "The sealed credential does not open as this connector's credential, or this model provider's key for its kind, of this project with the project's key.", body = PlatformError),
        (status = 502, description = "The credential store cannot be reached now.", body = PlatformError),
    ),
)]
async fn perform_handler(
    State(platform): State<Platform>,
    Path((project, act)): Path<(String, String)>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let (admin, payload) =
        match console_admin::<PayloadBody>(&platform, &headers, &project, body).await {
            Ok(found) => found,
            Err(refused) => return refused,
        };
    let Ok(act) = ActId::parse(&act) else {
        return platform_error(StatusCode::NOT_FOUND, PerformRefusal::NotFound.to_string());
    };
    let sealed = payload.sealed.as_ref();
    match perform((&platform.identity, &platform), &admin, &act, sealed).await {
        Ok(performed) => Json(PerformedBody {
            id: act.to_string(),
            kind: performed.kind.as_str().to_owned(),
            state: "performed".to_owned(),
            revocation_id: performed
                .revocation
                .map(|revocation| revocation.to_string()),
            secret: performed.secret,
        })
        .into_response(),
        Err(refusal) => perform_refusal(&refusal),
    }
}

/// The answer of an act that was not performed.
fn perform_refusal(refusal: &PerformRefusal) -> Response {
    let status = match refusal {
        PerformRefusal::NotFound
        | PerformRefusal::Effect(
            EffectRefusal::NoCredential | EffectRefusal::Untrusted | EffectRefusal::NoApp,
        ) => StatusCode::NOT_FOUND,
        PerformRefusal::Payload => StatusCode::BAD_REQUEST,
        PerformRefusal::Refused(ActRefusal::Performed)
        | PerformRefusal::Effect(
            EffectRefusal::Outdated
            | EffectRefusal::OtherTicket
            | EffectRefusal::AppListed
            | EffectRefusal::PlatformClient,
        ) => StatusCode::CONFLICT,
        PerformRefusal::Refused(_) => StatusCode::FORBIDDEN,
        PerformRefusal::Effect(EffectRefusal::OtherKind) => StatusCode::UNPROCESSABLE_ENTITY,
        PerformRefusal::Effect(EffectRefusal::Vault(refused)) => vault_status(*refused),
        PerformRefusal::Store(_) | PerformRefusal::Effect(EffectRefusal::Store(_)) => {
            return internal();
        }
    };
    match refusal {
        PerformRefusal::Effect(EffectRefusal::AppListed) => {
            platform_refusal(status, refusal.to_string(), Reason::AppListed)
        }
        PerformRefusal::Effect(EffectRefusal::PlatformClient) => {
            platform_refusal(status, refusal.to_string(), Reason::PlatformClient)
        }
        _ => platform_error(status, refusal.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;

    use crate::http::contract::round_trips;

    use super::super::http::{
        EmptyBody, ProvidersBody, SessionBody, SignInBody, SignInRequestBody,
    };
    use super::{
        ActBody, ActRequestBody, AppNameBody, EffectRefusal, PayloadBody, PerformRefusal,
        PerformedBody, perform_refusal,
    };

    const GOVERNANCE: &str = "external/governance.openapi.json";

    #[test]
    fn its_bodies_match_the_governance_contract() {
        round_trips::<ProvidersBody>(GOVERNANCE, "Providers");
        round_trips::<SignInRequestBody>(GOVERNANCE, "SignInRequest");
        round_trips::<SignInBody>(GOVERNANCE, "SignIn");
        round_trips::<SessionBody>(GOVERNANCE, "ConsoleSession");
        round_trips::<EmptyBody>(GOVERNANCE, "Empty");
        round_trips::<ActRequestBody>(GOVERNANCE, "ActRequest");
        round_trips::<AppNameBody>(GOVERNANCE, "AppName");
        round_trips::<ActBody>(GOVERNANCE, "Act");
        round_trips::<PerformedBody>(GOVERNANCE, "PerformedAct");
        round_trips::<PayloadBody>(GOVERNANCE, "ActPayload");
    }

    /// The body of a refused perform, as JSON.
    async fn body_of(refusal: PerformRefusal) -> (StatusCode, serde_json::Value) {
        let answer = perform_refusal(&refusal);
        let status = answer.status();
        let bytes = axum::body::to_bytes(answer.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn an_app_refused_as_listed_or_as_the_platform_client_names_its_case() {
        let listed = EffectRefusal::AppListed.to_string();
        let (status, body) = body_of(EffectRefusal::AppListed.into()).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["error"], listed.as_str());
        assert_eq!(body["reason"], "app_listed");
        let client = EffectRefusal::PlatformClient.to_string();
        let (status, body) = body_of(EffectRefusal::PlatformClient.into()).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["error"], client.as_str());
        assert_eq!(body["reason"], "platform_client");
        // Every other refusal keeps its body as it was, its words alone.
        let outdated = EffectRefusal::Outdated.to_string();
        let (status, body) = body_of(EffectRefusal::Outdated.into()).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body, serde_json::json!({ "error": outdated }));
    }
}
