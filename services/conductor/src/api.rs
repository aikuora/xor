//! The APIs conductor serves and the `OpenAPI` document of each, built from its routes' own
//! declarations, so a document cannot differ from the code that answers it.

use utoipa::openapi::security::{
    ApiKey, ApiKeyValue, Http, HttpAuthScheme, HttpBuilder, SecurityScheme,
};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;

use crate::platform::Platform;
use crate::{
    agents, credentials, deploys, events, governance, identity, metering, record, runs, tenancy,
};

/// Declares the bearer credential a document's operations name in their `security`.
struct Bearer(&'static str);

/// The operator's credential, which `conductor install` made.
const OPERATOR: Bearer = Bearer("operator");
/// A credential that lets a builder deploy one project for an hour.
const DEPLOY: Bearer = Bearer("deploy");

impl Modify for Bearer {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            self.0,
            SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
        );
    }
}

/// Declares console's session cookie, which the governance API's operations name.
struct SessionCookie;

impl Modify for SessionCookie {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "session",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::with_description(
                "__Host-xor_session",
                "A project admin's console session in one project, set when they sign in.",
            ))),
        );
    }
}

/// Declares the governance token a governance client holds, which the governance API's operations
/// name beside the session cookie.
struct GovernanceTokens;

impl Modify for GovernanceTokens {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "governance",
            signed_token(
                "A governance token of one project admin in one project (RFC 9068), which a governance client the installer registered trades a sign-in's one-time code for at `tradeCode`.",
            ),
        );
    }
}

/// A JWT conductor signs, sent as `Authorization: Bearer`.
fn signed_token(description: &str) -> SecurityScheme {
    let token = HttpBuilder::new()
        .scheme(HttpAuthScheme::Bearer)
        .bearer_format("JWT")
        .description(Some(description))
        .build();
    SecurityScheme::Http(token)
}

/// Declares the end user's platform token, which the end user's operations name, and the app's
/// HTTP Basic, which the token exchange's operations name.
struct EndUsers;

impl Modify for EndUsers {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "bearer",
            signed_token(
                "A platform token of one person in one project, which the token exchange answers.",
            ),
        );
        let app = HttpBuilder::new()
            .scheme(HttpAuthScheme::Basic)
            .description(Some(
                "An app's client id and the secret adding it answered, each form-encoded (RFC 6749, section 2.3.1).",
            ))
            .build();
        components.add_security_scheme("app", SecurityScheme::Http(app));
    }
}

/// Declares the keys that tell the internal APIs' callers apart, each sent as a bearer credential.
struct Callers(&'static [(&'static str, &'static str)]);

/// The work API's callers.
const WORKERS: Callers = Callers(&[
    (
        "project",
        "A project's own key, the HMAC-SHA256 of its id under `sandbox`'s key, in unpadded base64url, which only that project's process holds and only that project's routes take.",
    ),
    (
        "sandbox",
        "The key of `sandbox`'s pair with conductor, which only `sandbox`'s main process holds.",
    ),
]);
/// The record-before-sending API's caller.
const RECORDERS: Callers = Callers(&[("egress", "The key of `egress`'s pair with conductor.")]);

impl Modify for Callers {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        for (name, description) in self.0 {
            let key = HttpBuilder::new()
                .scheme(HttpAuthScheme::Bearer)
                .description(Some(*description))
                .build();
            components.add_security_scheme(*name, SecurityScheme::Http(key));
        }
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Operation API",
        version = "0.6.0",
        description = "What an operator asks of the platform, with the credential `conductor install` made: projects with the OIDC providers they trust, each governed through its invitation or, on an engine with a team issuer, by the builder's team, whose role claim names its admins, each provider's client secret sealed for the project's key and stored once, the engine's own public key, which the team issuer checks the engine's client assertions with, the credentials that let a builder deploy a project for an hour, each naming the person who deploys with it, whom the operator states and the engine believes, or no one, a project's newest agent sessions with each one's trace: its turns' model steps and tool calls, never their content, and a project's usage over a period: its model tokens, executions and compute, per meter and kind and per person who asked."
    ),
    modifiers(&OPERATOR)
)]
struct OperationDocument;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Events",
        version = "0.1.0",
        description = "What happened in the engine, for the operator that runs it: every entry of each project's action record, once it commits, as a CloudEvents 1.0 event in structured JSON, with the entry's number in its project (`seq`) and its place in the whole engine (`position`), each a string of decimal digits. An event's `data` names only ids, kinds, outcomes, declared names, numbers and usage, never content or personal data, and holds no field its schema does not name. The operator reads the events of every project it runs by position, and one project's by `seq`, page by page or streamed as server-sent events after `Last-Event-ID`, with at most 8 streams open on a replica. Events are kept 30 days unless the operator configured otherwise; a cursor below the highest one retention deleted is answered `410` with the oldest kept, one at or above it is answered even when nothing is kept after it, and no cursor starts at the oldest event kept."
    ),
    modifiers(&OPERATOR)
)]
struct EventsDocument;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Deploy API",
        version = "0.4.0",
        description = "What a builder asks of the platform, with a deploy credential of the project: upload a version's bundle, kept with the person its credential names, and read how its build went, what waits for a project admin, which model providers it declares still need a key, who deployed it, and how many more project admins' approvals the project's review setting needs for its changes."
    ),
    modifiers(&DEPLOY)
)]
struct DeployDocument;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Platform API",
        version = "0.11.0",
        description = "What apps and their end users ask of a project: the token exchange, where an app trades its end user's ID token, with the app's HTTP Basic, for a platform token of that person (RFC 8693), the revocation of a person's tokens (RFC 7009), and the public keys that check platform tokens; with a platform token, tool calls and the approvals of their writes, each read and answered by the person who asked with an action node and the version of the interface tree it is shown in, and sessions with the agents of its newest version, each belonging to the person who opened it, each message starting a turn whose durable events are read after a sequence or streamed with the live text of its answers. Every end user's route refuses a session cookie. What a project admin governs is the governance API's."
    ),
    modifiers(&EndUsers),
    components(schemas(agents::LiveTextBody))
)]
struct PlatformDocument;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Governance",
        version = "0.2.0",
        description = "What a project's admins govern: the sign-in at the project's OIDC providers and its sessions, with the session's person and project; the version that waits with its changes, the project's versions with who approved each, the Grants, each connector's credential, each declared model provider's key, the apps the project trusts, the review setting, the admin acts a project admin signs in again for (approving a version's changes, entering and revoking a connector's credential or a model provider's key, adding and removing an app, turning the review setting on or off), revoking a Grant, and where each revocation stands. While the review setting is on, a version's changes pass only with the approval of a project admin other than the person who deployed it, and, when its deploy named no one, with those of two different project admins. A governance client the installer registered sends a person to `authorize`, gets a one-time code back at its redirect address, and trades it with its PKCE verifier at `tradeCode` for a short-lived governance token, read at `readGovernor` and ended at `signOutGovernance`; an act asked with one is performed with the code of a sign-in its client made for that act. Every route that needs a person takes a governance token or a session cookie, never both, and checks it and the project-admin role again; every request with a session cookie that changes something comes from the platform's own origin, and every body but the code trade's is JSON. Its routes alone answer across origins, and only to an origin a registered governance client calls from: a preflight is answered `204`, allowing `GET` and `POST` with `authorization` and `content-type` for 600 seconds, and every answer allows that origin, never with credentials."
    ),
    modifiers(&SessionCookie, &GovernanceTokens)
)]
struct GovernanceDocument;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Work",
        version = "0.6.2",
        description = "sandbox asks conductor which projects have work, then for a project's next run or build, asks before each call a run makes whether it may leave and with which request, signed by conductor, which sandbox carries to egress as it is, and returns how each run and build ended. A build sends the component it compiled, then its result, which names that component's SHA-256; a run names its version and that SHA-256, and sandbox reads the version's component when it has not kept it compiled. Only sandbox's main process, with its key, reads which projects have work, and each project's routes answer only that project's process, with the project's own key."
    ),
    modifiers(&WORKERS)
)]
struct WorkDocument;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Record before sending",
        version = "0.7.2",
        description = "conductor records a run's call or a model call before egress sends it only with the request conductor signed for it, checked again here, so egress records only what conductor asked for. It records a run's call only while the run's tool uses its endpoint with a Grant that applies and its connector has a live credential, as the run's next sequence up to 16, with at most one call to an endpoint a Grant approved as a write; and a model call before egress sends it, only as the current model step of a running turn of its session, on the provider and model the newest version gives its agent, with a key live for the provider's name and kind, once per session step, then its outcome once, with the usage the provider reported. egress sends only after a call is answered 201. Only egress, with the key of its pair with conductor, records."
    ),
    modifiers(&RECORDERS)
)]
struct RecordDocument;

/// The platform API, for apps and their end users: `contracts/external/platform.openapi.json`.
pub fn platform() -> OpenApiRouter<Platform> {
    OpenApiRouter::with_openapi(PlatformDocument::openapi())
        .merge(governance::platform_router())
        .merge(runs::platform_router())
        .merge(identity::platform_router())
        .merge(agents::platform_router())
}

/// The governance API, for a project's admins: `contracts/external/governance.openapi.json`.
pub fn governance() -> OpenApiRouter<Platform> {
    OpenApiRouter::with_openapi(GovernanceDocument::openapi())
        .merge(identity::governance_router())
        .merge(governance::governance_router())
        .merge(deploys::governance_router())
        .merge(credentials::governance_router())
        .merge(tenancy::governance_router())
}

/// The operation API, for operators: `contracts/external/operation.openapi.json`.
pub fn operation() -> OpenApiRouter<Platform> {
    OpenApiRouter::with_openapi(OperationDocument::openapi())
        .merge(tenancy::operation_router())
        .merge(identity::operation_router())
        .merge(agents::operation_router())
        .merge(metering::operation_router())
}

/// The events API, for operators: `contracts/external/events.openapi.json`.
pub fn events() -> OpenApiRouter<Platform> {
    OpenApiRouter::with_openapi(EventsDocument::openapi()).merge(events::router())
}

/// The deploy API, for builders: `contracts/external/deploy.openapi.json`.
pub fn deploy() -> OpenApiRouter<Platform> {
    OpenApiRouter::with_openapi(DeployDocument::openapi()).merge(deploys::deploy_router())
}

/// The work API, for `sandbox`: `contracts/internal/work.openapi.json`.
pub fn work() -> OpenApiRouter<Platform> {
    OpenApiRouter::with_openapi(WorkDocument::openapi())
        .merge(runs::internal_router())
        .merge(deploys::internal_router())
}

/// The record-before-sending API, for `egress`: `contracts/internal/record.openapi.json`.
pub fn record() -> OpenApiRouter<Platform> {
    OpenApiRouter::with_openapi(RecordDocument::openapi()).merge(record::internal_router())
}

#[cfg(test)]
mod tests;
