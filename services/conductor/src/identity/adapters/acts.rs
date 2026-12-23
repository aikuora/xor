//! The governance API's routes for admin acts: one is asked for first, about what it names, then
//! performed once with its payload, which performs its effect. A session's act is answered with
//! the sign-in to make for it and performed by the same session; a governance token's is performed
//! by a governance token of its person with the code of the sign-in its client made for it.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State, rejection::BytesRejection};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::http::{
    PlatformError, Reason, internal, platform_error, platform_refusal, vault_status,
};
use crate::ids::ActId;
use crate::platform::Platform;

use super::super::application::{PerformRefusal, Proof, ask, perform};
use super::super::domain::ActRefusal;
use super::super::ports::EffectRefusal;
use super::act_bodies::{ActBody, ActRequestBody, PayloadBody, PerformedBody};
use super::answers::{governed, ports, start_refusal, started};

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(ask_handler))
        .routes(routes!(perform_handler))
}

/// Asks for an act. In a session, it is answered with the sign-in to make for it at the session
/// person's provider, which asks them to authenticate again now; with a governance token, its
/// client sends its person to `authorize` with the act.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/acts",
    operation_id = "askAct",
    security(("governance" = []), ("session" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    request_body = ActRequestBody,
    responses(
        (status = 201, description = "Asked: sign in again for it.", body = ActBody,
            headers(("Set-Cookie" = String, description = "`__Host-xor_sign_in`, for 10 minutes, when a session asked it."))),
        (status = 400, description = "Not one such request.", body = PlatformError),
        (status = 401, description = "No governance token or session of this project.", body = PlatformError),
        (status = 403, description = "A session's request not from the platform's own console, or its person is not a project admin.", body = PlatformError),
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
    let (admin, asked) = match governed::<ActRequestBody>(&platform, &headers, &project, body).await
    {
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
                authorization_url: asked
                    .started
                    .as_ref()
                    .map(|begun| begun.authorization_url.clone()),
            });
            match &asked.started {
                Some(begun) => started(&begun.cookie, StatusCode::CREATED, body),
                None => (StatusCode::CREATED, body).into_response(),
            }
        }
        Err(refusal) => start_refusal(&refusal),
    }
}

/// Performs an act once, within 5 minutes of the sign-in made for it: a session's act by the same
/// session, a governance token's by a governance token of its person, with the code of the
/// sign-in made for it through that token's client and the verifier of its challenge.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/acts/{act_id}/perform",
    operation_id = "performAct",
    security(("governance" = []), ("session" = [])),
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("act_id" = String, Path, format = "uuid"),
    ),
    request_body = PayloadBody,
    responses(
        (status = 200, description = "Performed, with its effect; approving changes a review setting keeps waiting for another project admin is performed as their review.", body = PerformedBody),
        (status = 400, description = "Not one such request, or not the act's payload: entering a credential carries exactly one sealed credential, of the format, and no other act carries one.", body = PlatformError),
        (status = 401, description = "No governance token or session of this project.", body = PlatformError),
        (status = 403, description = "A session's request not from the platform's own console, not a project admin, without a sign-in made for the act after it was asked for in the last 5 minutes, or, for a governance token's act, without the unspent code of that sign-in through the token's client and its verifier; or, as `review.deployer`, the person who deployed the version approves its changes while the review setting is on, which is recorded.", body = PlatformError),
        (status = 404, description = "No such act of this session, or of this person's governance tokens; for revoking, the connector or the model provider has no live credential; for adding an app, the project does not trust its issuer; for removing one, the project does not list it.", body = PlatformError),
        (status = 409, description = "The act was already performed, the version is no longer the newest or its manifest is not the one shown, the sealed credential names another ticket or one already spent, or the app added is listed already by a project at that issuer, this one or another, or is this project's own platform client there; as `review.same_person`, the project admin who reviewed a version whose deploy named no one approves it again; as `review.too_few_admins`, the review setting is turned on while the project has fewer than two project admins. Each refusal of the review setting is recorded.", body = PlatformError),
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
    let (admin, payload) = match governed::<PayloadBody>(&platform, &headers, &project, body).await
    {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    let Ok(act) = ActId::parse(&act) else {
        return platform_error(StatusCode::NOT_FOUND, PerformRefusal::NotFound.to_string());
    };
    let proof = match (&payload.code, &payload.code_verifier) {
        (Some(code), Some(verifier)) => Some(Proof { code, verifier }),
        _ => None,
    };
    let carried = (payload.sealed.as_ref(), proof);
    match perform((&platform.identity, &platform), &admin, &act, carried).await {
        Ok(performed) => Json(PerformedBody {
            id: act.to_string(),
            kind: performed.kind.as_str().to_owned(),
            state: "performed".to_owned(),
            revocation_id: performed
                .revocation
                .map(|revocation| revocation.to_string()),
            secret: performed.secret,
            needed: performed.needed,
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
            | EffectRefusal::PlatformClient
            | EffectRefusal::SamePerson
            | EffectRefusal::TooFewAdmins,
        ) => StatusCode::CONFLICT,
        PerformRefusal::Refused(_)
        | PerformRefusal::Code
        | PerformRefusal::Effect(EffectRefusal::Deployer) => StatusCode::FORBIDDEN,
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

    use super::super::act_bodies::AppNameBody;
    use super::super::governed_bodies::{
        CodeTradeBody, GovernanceSignOutBody, GovernanceTokenBody, GovernorBody, GrantErrorBody,
    };
    use super::super::http::{
        EmptyBody, ProvidersBody, SessionBody, SignInBody, SignInRequestBody,
    };
    use super::{
        ActBody, ActRequestBody, EffectRefusal, PayloadBody, PerformRefusal, PerformedBody,
        perform_refusal,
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
        round_trips::<CodeTradeBody>(GOVERNANCE, "CodeTrade");
        round_trips::<GovernanceTokenBody>(GOVERNANCE, "GovernanceToken");
        round_trips::<GrantErrorBody>(GOVERNANCE, "GrantError");
        round_trips::<GovernorBody>(GOVERNANCE, "Governor");
        round_trips::<GovernanceSignOutBody>(GOVERNANCE, "GovernanceSignOut");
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
