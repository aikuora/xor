//! The bodies of the governance API's admin acts: the act asked for and what it names, the act
//! asked, what performing it carries, and the act performed.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use protocol::{ModelProvider, Sealed};

use crate::ids::VersionId;
use crate::tenancy;

use super::super::domain::{Act, ActKind, Target};

pub fn kinds() -> utoipa::openapi::schema::Object {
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
/// and kind, adding or removing an app names it, and setting the review names whether it is
/// `required`. Any other field, an issuer among them, is ignored: its sign-in is always made at
/// the issuer its person signed in through.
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
    }),
    json!({"kind": "set_review", "required": true})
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
    /// Whether `set_review` turns the project's review setting on, so a version's changes wait
    /// for a project admin other than the person who deployed it, or off. It is turned on only
    /// while the project has two project admins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
}

impl ActRequestBody {
    /// The act asked for, when its kind and what it names fit.
    pub fn act(&self) -> Option<Act> {
        let kind = ActKind::parse(&self.kind)?;
        kind.about(self.target()?)
    }

    /// What it names: a version with its hash, a connector, a model provider with the purpose
    /// `model`, an app, or the review setting's value, and nothing else beside it.
    fn target(&self) -> Option<Target> {
        let version = (&self.version_id, &self.manifest_hash);
        if let Some(required) = self.required {
            let alone = matches!(
                (
                    version,
                    &self.connector,
                    &self.purpose,
                    &self.provider,
                    &self.app
                ),
                ((None, None), None, None, None, None)
            );
            return alone.then_some(Target::Review { required });
        }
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
/// any other act; for an act asked with a governance token, also the one-time code of the sign-in
/// its client made for it, and the verifier of that sign-in's challenge.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ActPayload, examples(
    json!({}),
    json!({"sealed": {
        "format": 1,
        "key": "00000000-0000-4000-8000-000000000001",
        "ticket": "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b",
        "enc": "ZIScMTQ3ByCSFmZU51a5DQMpelsVPXzP9nAVK3zW6ts",
        "ciphertext": "36_qrdYi1t-s3hkVQmXJw8WBR5e28Ac4KcVDkkk-Mlzmug"
    }}),
    json!({
        "code": "Zk3pV0b8Jq1cX2mY7tR4wL9sN6dE5aH0uI3oP8gF2kA",
        "code_verifier": "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
    })
))]
pub struct PayloadBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(schema_with = sealed_format)]
    pub sealed: Option<Sealed>,
    /// The code the act's sign-in sent back to the client's redirect address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(min_length = 1)]
    pub code: Option<String>,
    /// The verifier of the challenge the client sent with the act's sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(min_length = 43, max_length = 128)]
    pub code_verifier: Option<String>,
}

/// The published sealed credential format, which the payload refers to instead of copying.
fn sealed_format() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
    <Sealed as utoipa::PartialSchema>::schema()
}

/// An act just asked for; entering a credential carries the ticket the sealed credential must
/// name, and the project's public key to seal it for, with its id. Asked in a session, it carries
/// the sign-in to make for it, and the answer also sets the sign-in cookie; asked with a
/// governance token, the client sends its person to the governance API's `authorize` with the act.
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
    /// Where to sign in again for the act, only when a session asked it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uri")]
    pub authorization_url: Option<String>,
}

/// An act, once performed; revoking a credential names its revocation, whose state the console
/// follows, adding an app carries the secret it was given, and approving a version's changes says
/// how many more project admins' approvals they need: none once they pass, and one after the first
/// approval of a version whose deploy named no one, under the review setting.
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
    }),
    json!({
        "id": "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40",
        "kind": "approve_changes",
        "state": "performed",
        "revocation_id": null,
        "needed": 1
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
    /// How many more project admins' approvals the version's changes need: only when
    /// `approve_changes` was performed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(minimum = 0)]
    pub needed: Option<u32>,
}
