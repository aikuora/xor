//! The wire types of the signed-request contract: the request `conductor` signs for each call that
//! needs a credential, a connector call, a model call or an OIDC code exchange, as a compact JWS
//! (RFC 7515) of a header and claims. `egress` and `vault` act on a request only once its signature
//! checks, and only on what its claims name, so a credential opens and a call leaves only as
//! `conductor` allowed it.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::openapi::schema::{
    AdditionalProperties, Object, ObjectBuilder, OneOfBuilder, Schema, SchemaFormat, Type,
};
use utoipa::openapi::{Ref, RefOr};
use utoipa::{PartialSchema, ToSchema};

use crate::{Declaration, ModelProvider, ProviderKind, Purpose, methods, one_of};

/// The `typ` of a signed request's header, which no other token of the platform has, so a
/// platform token never passes as a request, nor a request as a platform token.
pub const REQUEST_TYPE: &str = "request+jwt";
/// The one algorithm a request is signed with, whatever its header says.
pub const REQUEST_ALGORITHM: &str = "EdDSA";
/// How long a request is valid from `conductor`'s clock, in seconds: it is used within seconds of
/// being issued, and a replay gets a new one.
pub const REQUEST_LIFETIME_SECONDS: i64 = 120;
/// How far a checking unit's clock may be from `conductor`'s, in seconds.
pub const REQUEST_LEEWAY_SECONDS: i64 = 30;
/// The largest claims a request has, as JSON: a call's facts of `CALL_BODY_MAX_BYTES`, a JSON
/// string in which every byte may take two, and 16 KiB for its path, its declaration of up to 64
/// facts, its names and its other claims.
const CLAIMS_MAX_BYTES: usize = 2 * crate::CALL_BODY_MAX_BYTES + 16 * 1024;
/// The longest signed request a unit reads: its largest claims in base64url, and 1 KiB for its
/// header and its signature.
pub const SIGNED_REQUEST_MAX_CHARS: usize = 4 * CLAIMS_MAX_BYTES / 3 + 1024;

/// The key id every example names.
const KID_EXAMPLE: &str = "q3ZkFkcwDqfK1yJ2u8aXp5rDCVS0oJ0cXrUuTfNN3wM";

/// An example of a signed request, the example header with `$claims`, the claims of one purpose's
/// example in base64url, and a signature that checks with no key.
macro_rules! example_request {
    ($claims:literal) => {
        concat!(
            "eyJhbGciOiJFZERTQSIsInR5cCI6InJlcXVlc3Qrand0Iiwia2lkIjoicTNaa0ZrY3dEcWZLMXlKMnU4YVhwNXJEQ1ZTMG9KMGNYclV1VGZOTjN3TSJ9.",
            $claims,
            ".AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        )
    };
}

/// An example of a connector call's signed request.
pub const SIGNED_REQUEST_EXAMPLE: &str = example_request!(
    "eyJqdGkiOiI4YzJlNWY0YS0xYjNkLTRlNmYtOWEwYi0yYzNkNGU1ZjZhN2IiLCJpYXQiOjE3OTgxNTY4MDAsImV4cCI6MTc5ODE1NjkyMCwicHJvamVjdF9pZCI6IjBiMGU3ZjRlLTdjNTUtNGM0ZS05ZDU1LTZiMWQyZjBjOWEwMSIsInB1cnBvc2UiOiJjb25uZWN0b3IiLCJydW5faWQiOiI1ZjNjMmExMC05YjFlLTRkM2EtOGY2MS0yYzdlOWQ0YjhhMjIiLCJzdGVwX2lkIjoiM2E3YzllMjEtNGI1ZC00ZjZlLThhMWItMmMzZDRlNWY2YTdiIiwic2VxdWVuY2UiOjEsImNvbm5lY3RvciI6Im5vdGVzIiwiZW5kcG9pbnQiOiJjcmVhdGUiLCJtZXRob2QiOiJQT1NUIiwicGF0aCI6Ii9ub3RlcyIsImRlY2xhcmF0aW9uIjp7ImJvZHkiOlsidGV4dCJdfSwiZmFjdHMiOiJ7XCJ0ZXh0XCI6XCJoZWxsb1wifSJ9"
);
/// An example of a model call's signed request.
pub(crate) const MODEL_REQUEST_EXAMPLE: &str = example_request!(
    "eyJqdGkiOiI4YzJlNWY0YS0xYjNkLTRlNmYtOWEwYi0yYzNkNGU1ZjZhN2IiLCJpYXQiOjE3OTgxNTY4MDAsImV4cCI6MTc5ODE1NjkyMCwicHJvamVjdF9pZCI6IjBiMGU3ZjRlLTdjNTUtNGM0ZS05ZDU1LTZiMWQyZjBjOWEwMSIsInB1cnBvc2UiOiJtb2RlbCIsInNlc3Npb25faWQiOiIyYzlkNGUxZi03YTNiLTRjNWQtOGU2Zi0xYTJiM2M0ZDVlNmYiLCJzZXNzaW9uX3N0ZXAiOiJ0MS9hMS8xIiwicHJvdmlkZXIiOnsibmFtZSI6ImFudGhyb3BpYyIsImtpbmQiOiJhbnRocm9waWMifSwibW9kZWwiOiJjbGF1ZGUtc29ubmV0LTQtNSJ9"
);
/// An example of a code exchange's signed request.
pub(crate) const OIDC_REQUEST_EXAMPLE: &str = example_request!(
    "eyJqdGkiOiI4YzJlNWY0YS0xYjNkLTRlNmYtOWEwYi0yYzNkNGU1ZjZhN2IiLCJpYXQiOjE3OTgxNTY4MDAsImV4cCI6MTc5ODE1NjkyMCwicHJvamVjdF9pZCI6IjBiMGU3ZjRlLTdjNTUtNGM0ZS05ZDU1LTZiMWQyZjBjOWEwMSIsInB1cnBvc2UiOiJvaWRjLWNsaWVudCIsImlzc3VlciI6Imh0dHBzOi8vYWNjb3VudHMuYWNtZS5leGFtcGxlIn0"
);

/// The schema of a signed request as it travels: a compact JWS, three parts in base64url.
#[must_use]
pub fn signed_request() -> Object {
    ObjectBuilder::new()
        .schema_type(Type::String)
        .description(Some(
            "A request conductor signed: a compact JWS (RFC 7515) of a `RequestHeader` and `RequestClaims`, signed with EdDSA (RFC 8037).",
        ))
        .pattern(Some("^[A-Za-z0-9_-]+\\.[A-Za-z0-9_-]+\\.[A-Za-z0-9_-]+$"))
        .max_length(Some(SIGNED_REQUEST_MAX_CHARS))
        .build()
}

fn algorithm() -> Object {
    one_of(&[REQUEST_ALGORITHM])
}

fn request_type() -> Object {
    one_of(&[REQUEST_TYPE])
}

/// A signed request's header: the algorithm, its type, and the key that signed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"alg": "EdDSA", "typ": "request+jwt", "kid": KID_EXAMPLE})))]
pub struct RequestHeader {
    #[schema(schema_with = algorithm)]
    pub alg: String,
    #[schema(schema_with = request_type)]
    pub typ: String,
    /// The RFC 7638 thumbprint of the signing key's public half, in unpadded base64url.
    #[schema(pattern = "^[A-Za-z0-9_-]{43}$")]
    pub kid: String,
}

/// What a connector call's request names: the step it is, as `conductor` saved it when the run
/// asked for it, its sequence within the run, and the endpoint, its declaration and the call's facts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CallClaims {
    #[schema(format = "uuid")]
    pub run_id: String,
    #[schema(format = "uuid")]
    pub step_id: String,
    /// The call's place among the run's calls, from 1.
    #[schema(minimum = 1)]
    pub sequence: u32,
    #[schema(min_length = 1, max_length = 64)]
    pub connector: String,
    /// The endpoint's name within its connector, by which the tool calls it.
    #[schema(min_length = 1, max_length = 64)]
    pub endpoint: String,
    #[schema(schema_with = methods)]
    pub method: String,
    #[schema(min_length = 1, max_length = 1024)]
    pub path: String,
    /// The endpoint's declaration, as `conductor` read the call's body with it; absent for a Grant
    /// kept without one, which takes any field of the body as a fact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declaration: Option<Declaration>,
    /// The call's facts in canonical form, as its step keeps them, the empty text when it has none:
    /// for a write, the facts its person approved. At most 65,536 bytes of UTF-8.
    #[schema(max_length = 65536)]
    pub facts: String,
}

/// What a model call's request names: the session and its session step it answers, and the
/// provider, by its declared name and kind, and the model it is sent to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelClaims {
    #[schema(format = "uuid")]
    pub session_id: String,
    /// The session step of a model call: `t<turn>/a<answer>/<attempt>`.
    #[schema(pattern = "^t[0-9]{1,9}/a[0-9]{1,9}/[0-9]{1,9}$")]
    pub session_step: String,
    pub provider: ModelProvider,
    #[schema(pattern = "^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")]
    pub model: String,
}

/// What a code exchange's request names: the issuer whose client secret it opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OidcClaims {
    #[schema(min_length = 1, max_length = 255)]
    pub issuer: String,
}

/// What a request is for, and what it names for that purpose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "purpose", rename_all = "kebab-case")]
pub enum RequestPurpose {
    Connector(CallClaims),
    Model(ModelClaims),
    OidcClient(OidcClaims),
}

impl RequestPurpose {
    /// The purpose, as the credential it opens is filed under.
    #[must_use]
    pub fn purpose(&self) -> Purpose {
        match self {
            Self::Connector(_) => Purpose::Connector,
            Self::Model(_) => Purpose::Model,
            Self::OidcClient(_) => Purpose::OidcClient,
        }
    }
}

/// A signed request's claims: its own id, used once, when `conductor` issued it and when it
/// expires, in seconds since the Unix epoch, the project, and what it is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestClaims {
    pub jti: String,
    pub iat: i64,
    pub exp: i64,
    pub project_id: String,
    #[serde(flatten)]
    pub purpose: RequestPurpose,
}

impl RequestClaims {
    /// The connector call these claims name, if they are for one.
    #[must_use]
    pub fn call(&self) -> Option<&CallClaims> {
        match &self.purpose {
            RequestPurpose::Connector(call) => Some(call),
            _ => None,
        }
    }

    /// The model call these claims name, if they are for one.
    #[must_use]
    pub fn model(&self) -> Option<&ModelClaims> {
        match &self.purpose {
            RequestPurpose::Model(model) => Some(model),
            _ => None,
        }
    }

    /// The code exchange these claims name, if they are for one.
    #[must_use]
    pub fn oidc(&self) -> Option<&OidcClaims> {
        match &self.purpose {
            RequestPurpose::OidcClient(oidc) => Some(oidc),
            _ => None,
        }
    }
}

/// The example claims of each purpose.
pub(crate) fn claims_examples() -> [Value; 3] {
    let common = |purpose: &str| {
        json!({
            "jti": "8c2e5f4a-1b3d-4e6f-9a0b-2c3d4e5f6a7b",
            "iat": 1_798_156_800,
            "exp": 1_798_156_920,
            "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
            "purpose": purpose,
        })
    };
    let with = |mut claims: Value, own: Value| {
        if let (Some(claims), Some(own)) = (claims.as_object_mut(), own.as_object()) {
            claims.extend(own.clone());
        }
        claims
    };
    [
        with(
            common("connector"),
            json!({
                "run_id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
                "step_id": "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b",
                "sequence": 1,
                "connector": "notes",
                "endpoint": "create",
                "method": "POST",
                "path": "/notes",
                "declaration": {"body": ["text"]},
                "facts": "{\"text\":\"hello\"}"
            }),
        ),
        with(
            common("model"),
            json!({
                "session_id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
                "session_step": "t1/a1/1",
                "provider": {"name": "anthropic", "kind": "anthropic"},
                "model": "claude-sonnet-4-5"
            }),
        ),
        with(
            common("oidc-client"),
            json!({"issuer": "https://accounts.acme.example"}),
        ),
    ]
}

/// One purpose's claims as one object: the claims every request has, the purpose, and that
/// purpose's own, refusing any other.
fn variant(purpose: Purpose, own: RefOr<Schema>) -> Object {
    let uuid = || {
        ObjectBuilder::new()
            .schema_type(Type::String)
            .format(Some(SchemaFormat::Custom("uuid".to_owned())))
    };
    let seconds = || ObjectBuilder::new().schema_type(Type::Integer);
    let mut object = ObjectBuilder::new()
        .schema_type(Type::Object)
        .property("jti", uuid().description(Some("The request's own id, used once.")))
        .required("jti")
        .property(
            "iat",
            seconds().description(Some(
                "When conductor issued it, in seconds since the Unix epoch.",
            )),
        )
        .required("iat")
        .property(
            "exp",
            seconds().description(Some(
                "When it expires, 120 seconds after it was issued; a checking unit allows 30 seconds for its own clock.",
            )),
        )
        .required("exp")
        .property("project_id", uuid())
        .required("project_id")
        .property("purpose", one_of(&[purpose.as_str()]))
        .required("purpose")
        .additional_properties(Some(AdditionalProperties::<Schema>::FreeForm(false)))
        .build();
    if let RefOr::T(Schema::Object(own)) = own {
        object.properties.extend(own.properties);
        object.required.extend(own.required);
    }
    object
}

/// Its schema is written here because utoipa's derive cannot refuse unknown fields beside a
/// flattened, tagged enum, and every internal schema refuses them.
impl PartialSchema for RequestClaims {
    fn schema() -> RefOr<Schema> {
        let provider = |schema: RefOr<Schema>| match schema {
            RefOr::T(Schema::Object(mut object)) => {
                object.properties.insert(
                    "provider".to_owned(),
                    Ref::from_schema_name(ModelProvider::name()).into(),
                );
                RefOr::T(Schema::Object(object))
            }
            other => other,
        };
        OneOfBuilder::new()
            .description(Some(
                "A signed request's claims: its own id, when conductor issued it and when it expires, the project, and what it is for, a connector call, a model call or an OIDC code exchange, with what that purpose names.",
            ))
            .item(variant(Purpose::Connector, CallClaims::schema()))
            .item(variant(Purpose::Model, provider(ModelClaims::schema())))
            .item(variant(Purpose::OidcClient, OidcClaims::schema()))
            .examples(claims_examples())
            .into()
    }
}

impl ToSchema for RequestClaims {
    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        schemas.push((ModelProvider::name().into_owned(), ModelProvider::schema()));
        schemas.push((ProviderKind::name().into_owned(), ProviderKind::schema()));
        schemas.push((Declaration::name().into_owned(), Declaration::schema()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_read_each_purpose_and_refuse_what_it_does_not_name() {
        for example in claims_examples() {
            let read: RequestClaims = serde_json::from_value(example.clone()).unwrap();
            assert_eq!(serde_json::to_value(&read).unwrap(), example);
        }
        let [connector, model, oidc] = claims_examples();
        let mut surprise = oidc.clone();
        surprise["surprise"] = json!(1);
        let mut crossed = model.clone();
        crossed["purpose"] = json!("oidc-client");
        let mut other = connector;
        other["purpose"] = json!("platform");
        let mut missing = oidc;
        missing.as_object_mut().unwrap().remove("project_id");
        for refused in [surprise, crossed, other, missing] {
            assert!(
                serde_json::from_value::<RequestClaims>(refused.clone()).is_err(),
                "{refused}"
            );
        }
    }

    #[test]
    fn each_purpose_is_the_credential_it_opens() {
        let purposes: Vec<Purpose> = claims_examples()
            .into_iter()
            .map(|example| {
                serde_json::from_value::<RequestClaims>(example)
                    .unwrap()
                    .purpose
                    .purpose()
            })
            .collect();
        assert_eq!(
            purposes,
            [Purpose::Connector, Purpose::Model, Purpose::OidcClient]
        );
    }
}
