//! The wire types of the credential contract: a project's public key, which `conductor` reads to
//! hand to whoever seals, what `egress` asks `vault` for, naming the purpose, and the credential
//! `vault` answers.

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::openapi::schema::{
    AdditionalProperties, ObjectBuilder, OneOfBuilder, Schema, SchemaFormat, Type,
};
use utoipa::openapi::{Ref, RefOr};
use utoipa::{PartialSchema, ToSchema};

use crate::{ProviderKind, Request, one_of, request_example};

/// The longest issuer a request for an OIDC client secret may name.
pub const ISSUER_MAX_CHARS: usize = 255;
/// The longest name a declared model provider may have.
pub const PROVIDER_NAME_MAX_CHARS: usize = 64;

/// The project every example of a project's own credential names.
const PROJECT_EXAMPLE: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";

/// A model provider a project declares: its name, unique in the project, and the API it speaks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"name": "anthropic", "kind": "anthropic"})))]
pub struct ModelProvider {
    #[schema(min_length = 1, max_length = 64)]
    pub name: String,
    pub kind: ProviderKind,
}

/// What `egress` asks `vault` for, naming the purpose: the credential of a call's connector, a
/// project's OIDC client secret for a code exchange with one of its providers, or the key of one
/// of its declared model providers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "purpose", rename_all = "kebab-case", deny_unknown_fields)]
pub enum CredentialRequest {
    /// The credential of `request.connector` in `request.project_id`, for that one call.
    Connector { request: Request },
    /// The client secret of the project's provider `issuer`.
    OidcClient { project_id: String, issuer: String },
    /// The key of the project's model provider `provider.name`, only if it was sealed for
    /// `provider.kind`.
    Model {
        project_id: String,
        provider: ModelProvider,
    },
}

/// One kind of request: an object of `purpose` and the other properties, refusing any other.
fn variant(purpose: &str, description: &str) -> ObjectBuilder {
    ObjectBuilder::new()
        .schema_type(Type::Object)
        .description(Some(description))
        .property("purpose", one_of(&[purpose]))
        .required("purpose")
        .additional_properties(Some(AdditionalProperties::<Schema>::FreeForm(false)))
}

/// Its schema is written here because utoipa's derive cannot refuse unknown fields in each kind
/// of a tagged enum, and every internal schema refuses them.
impl PartialSchema for CredentialRequest {
    fn schema() -> RefOr<Schema> {
        let connector = variant(
            "connector",
            "The credential of `request.connector` in `request.project_id`, for that one call.",
        )
        .property("request", Ref::from_schema_name(Request::name()))
        .required("request");
        let issuer = ObjectBuilder::new()
            .schema_type(Type::String)
            .min_length(Some(1))
            .max_length(Some(ISSUER_MAX_CHARS));
        let project = || {
            ObjectBuilder::new()
                .schema_type(Type::String)
                .format(Some(SchemaFormat::Custom("uuid".to_owned())))
        };
        let oidc_client = variant(
            "oidc-client",
            "The client secret of the project's provider `issuer`.",
        )
        .property("project_id", project())
        .required("project_id")
        .property("issuer", issuer)
        .required("issuer");
        let model = variant(
            "model",
            "The key of the project's model provider `provider.name`, only if it was sealed for `provider.kind`.",
        )
        .property("project_id", project())
        .required("project_id")
        .property("provider", Ref::from_schema_name(ModelProvider::name()))
        .required("provider");
        OneOfBuilder::new()
            .description(Some(
                "What `egress` asks `vault` for, naming the purpose: the credential of a call's connector, a project's OIDC client secret for a code exchange with one of its providers, or the key of one of its declared model providers.",
            ))
            .item(connector)
            .item(oidc_client)
            .item(model)
            .examples([
                json!({"purpose": "connector", "request": request_example()}),
                json!({
                    "purpose": "oidc-client",
                    "project_id": PROJECT_EXAMPLE,
                    "issuer": "https://accounts.acme.example"
                }),
                json!({
                    "purpose": "model",
                    "project_id": PROJECT_EXAMPLE,
                    "provider": {"name": "anthropic", "kind": "anthropic"}
                }),
            ])
            .into()
    }
}

impl ToSchema for CredentialRequest {
    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        schemas.push((Request::name().into_owned(), Request::schema()));
        <Request as ToSchema>::schemas(schemas);
        schemas.push((ModelProvider::name().into_owned(), ModelProvider::schema()));
        <ModelProvider as ToSchema>::schemas(schemas);
    }
}

/// A credential: a connector's, an OIDC client's or a model provider's key.
// It never derives `Debug`, so it cannot be printed whole.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"secret": "example-credential"})))]
pub struct Credential {
    #[schema(min_length = 1)]
    pub secret: String,
}

/// A project's public key for sealing, and its id, which a sealed credential names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({
    "key": "00000000-0000-4000-8000-000000000001",
    "public_key": "Hq0b6M6eN0UOm3S5Gm5xP3yE0y3Q4bFq9mZ8wK1c2Dk"
})))]
pub struct ProjectKey {
    #[schema(format = "uuid")]
    pub key: String,
    /// The X25519 public key: 32 bytes, unpadded base64url.
    #[schema(pattern = "^[A-Za-z0-9_-]{43}$")]
    pub public_key: String,
}
