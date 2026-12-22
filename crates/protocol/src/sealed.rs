//! The sealed credential format, a published contract whose provider is `vault`:
//! `contracts/external/sealed.schema.json` is generated from `Sealed`. A credential is sealed with
//! HPKE in base mode, DHKEM(X25519, HKDF-SHA256), HKDF-SHA256 and AES-128-GCM, for a project's
//! public key, with the `info` of `sealed_info` and an empty AAD, so bytes sealed for another
//! project, purpose, name, model provider kind or ticket do not open. Every byte string is
//! unpadded base64url.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::openapi::{Ref, RefOr, schema::Schema};

/// The format every sealed credential names; a sealer writes it, and `vault` opens no other.
pub const SEALED_FORMAT: u8 = 1;
/// The largest sealed credential a request may carry, as JSON, in bytes.
pub const SEALED_MAX_BYTES: usize = 4 * 1024;
/// Where an `OpenAPI` document of `contracts/` finds the format's schema.
pub const SEALED_SCHEMA_REF: &str = "../external/sealed.schema.json";
/// Unpadded base64url: what `enc` and `ciphertext` hold.
const BASE64URL_PATTERN: &str = "^[A-Za-z0-9_-]+$";

/// What a sealed credential is for: a connector's credential, a project's OIDC client secret,
/// named by its issuer, or a model key, named by its declared model provider.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, utoipa::ToSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum Purpose {
    Connector,
    OidcClient,
    Model,
}

impl Purpose {
    /// The purpose as the format writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connector => "connector",
            Self::OidcClient => "oidc-client",
            Self::Model => "model",
        }
    }

    /// The purpose the format writes as `text`, if any.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Connector, Self::OidcClient, Self::Model]
            .into_iter()
            .find(|purpose| purpose.as_str() == text)
    }
}

/// The API a declared model provider speaks: `anthropic`, the Messages API, or `openai`, the
/// Responses API. A model key is sealed for one kind, so it never opens for another under the
/// same name.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
#[schema(examples("anthropic"))]
pub enum ProviderKind {
    Anthropic,
    Openai,
}

impl ProviderKind {
    /// The kind as the formats write it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::Openai => "openai",
        }
    }

    /// The kind the formats write as `text`, if any.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Anthropic, Self::Openai]
            .into_iter()
            .find(|kind| kind.as_str() == text)
    }
}

/// A credential sealed for one project's key, for one purpose and name, with a ticket used once; a
/// model key also names its provider's kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "Sealed credential", example = example())]
pub struct Sealed {
    /// The format it is sealed in; this version is 1.
    #[schemars(extend("const" = 1))]
    pub format: u8,
    /// The id of the project's public key it is sealed for.
    #[schemars(extend("format" = "uuid"))]
    pub key: String,
    /// The one-use ticket `conductor` issued with the key for this entry.
    #[schemars(extend("format" = "uuid"))]
    pub ticket: String,
    /// The kind of the declared model provider a model key is sealed for; present only when the
    /// purpose is `model`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ProviderKind")]
    pub kind: Option<ProviderKind>,
    /// HPKE's encapsulated key: 32 bytes, unpadded base64url.
    #[schemars(regex(pattern = BASE64URL_PATTERN), length(equal = 43))]
    pub enc: String,
    /// The sealed credential with its tag, unpadded base64url.
    #[schemars(regex(pattern = BASE64URL_PATTERN), length(min = 23, max = SEALED_MAX_BYTES))]
    pub ciphertext: String,
}

/// A sealed credential's shape, with values that do not open.
fn example() -> Value {
    serde_json::json!({
        "format": 1,
        "key": "00000000-0000-4000-8000-000000000001",
        "ticket": "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b",
        "enc": "ZIScMTQ3ByCSFmZU51a5DQMpelsVPXzP9nAVK3zW6ts",
        "ciphertext": "36_qrdYi1t-s3hkVQmXJw8WBR5e28Ac4KcVDkkk-Mlzmug"
    })
}

/// Where the format's schema is published: an `OpenAPI` document refers to it instead of holding a
/// copy, so the document and the published format cannot differ.
impl utoipa::PartialSchema for Sealed {
    fn schema() -> RefOr<Schema> {
        RefOr::Ref(Ref::new(SEALED_SCHEMA_REF))
    }
}

impl utoipa::ToSchema for Sealed {}

/// The HPKE `info` every sealer and `vault` compute for a sealed credential: the canonical JSON of
/// `{format, kind, project, purpose, name, ticket}`, as UTF-8 bytes, with its keys in
/// lexicographic order (`format`, `kind`, `name`, `project`, `purpose`, `ticket`) and no
/// whitespace; `format` is the number `SEALED_FORMAT`, and each other value a JSON string, escaped
/// as `JSON.stringify` and `serde_json` both escape it. `project` and `ticket` are lowercase UUIDs,
/// `purpose` is `connector`, `oidc-client` or `model`, and `name` is the connector's name, the
/// OIDC provider's issuer or the declared model provider's name. `kind` is the model provider's
/// kind, and the key is absent when `kind` is `None`, as it is for every purpose but `model`.
#[must_use]
pub fn sealed_info(
    project: &str,
    purpose: Purpose,
    name: &str,
    kind: Option<ProviderKind>,
    ticket: &str,
) -> Vec<u8> {
    let text = |value: &str| Value::from(value).to_string();
    let kind = kind.map_or_else(String::new, |kind| {
        format!(r#""kind":{},"#, text(kind.as_str()))
    });
    format!(
        r#"{{"format":{SEALED_FORMAT},{kind}"name":{},"project":{},"purpose":{},"ticket":{}}}"#,
        text(name),
        text(project),
        text(purpose.as_str()),
        text(ticket)
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
    const TICKET: &str = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b";

    #[test]
    fn the_info_is_canonical_json_in_key_order() {
        let info = sealed_info(PROJECT, Purpose::Connector, "notes", None, TICKET);
        assert_eq!(
            String::from_utf8(info).unwrap(),
            format!(
                r#"{{"format":1,"name":"notes","project":"{PROJECT}","purpose":"connector","ticket":"{TICKET}"}}"#
            )
        );
    }

    #[test]
    fn the_info_escapes_its_strings_as_json_does() {
        let info = sealed_info(
            PROJECT,
            Purpose::OidcClient,
            "https://idp.example/\"a\\b\"\u{1}é",
            None,
            TICKET,
        );
        let text = String::from_utf8(info).unwrap();
        assert!(
            text.contains(r#""name":"https://idp.example/\"a\\b\"\u0001é""#),
            "{text}"
        );
        assert!(text.contains(r#""purpose":"oidc-client""#), "{text}");
    }

    #[test]
    fn a_model_keys_info_names_its_providers_kind_in_key_order() {
        let info = sealed_info(
            PROJECT,
            Purpose::Model,
            "anthropic",
            Some(ProviderKind::Anthropic),
            TICKET,
        );
        assert_eq!(
            String::from_utf8(info).unwrap(),
            format!(
                r#"{{"format":1,"kind":"anthropic","name":"anthropic","project":"{PROJECT}","purpose":"model","ticket":"{TICKET}"}}"#
            )
        );
    }

    #[test]
    fn a_model_keys_info_differs_by_kind_name_and_purpose() {
        let info = |purpose, name, kind| sealed_info(PROJECT, purpose, name, kind, TICKET);
        let bound = info(Purpose::Model, "main", Some(ProviderKind::Anthropic));
        for other in [
            info(Purpose::Model, "main", Some(ProviderKind::Openai)),
            info(Purpose::Model, "billing", Some(ProviderKind::Anthropic)),
            info(Purpose::Model, "main", None),
            info(Purpose::Connector, "main", Some(ProviderKind::Anthropic)),
            info(Purpose::Connector, "main", None),
        ] {
            assert_ne!(bound, other, "{}", String::from_utf8_lossy(&other));
        }
    }

    #[test]
    fn each_purpose_reads_and_writes_as_the_format_names_it() {
        for (purpose, text) in [
            (Purpose::Connector, "connector"),
            (Purpose::OidcClient, "oidc-client"),
            (Purpose::Model, "model"),
        ] {
            assert_eq!(purpose.as_str(), text);
            assert_eq!(Purpose::parse(text), Some(purpose));
            assert_eq!(serde_json::to_value(purpose).unwrap(), text);
        }
        assert_eq!(Purpose::parse("models"), None);
    }

    #[test]
    fn each_provider_kind_reads_and_writes_as_the_formats_name_it() {
        for (kind, text) in [
            (ProviderKind::Anthropic, "anthropic"),
            (ProviderKind::Openai, "openai"),
        ] {
            assert_eq!(kind.as_str(), text);
            assert_eq!(ProviderKind::parse(text), Some(kind));
            assert_eq!(serde_json::to_value(kind).unwrap(), text);
        }
        for text in ["Anthropic", "azure", "open-ai", ""] {
            assert_eq!(ProviderKind::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_sealed_model_key_carries_its_kind_and_others_carry_none() {
        let mut model = example();
        model["kind"] = "openai".into();
        let typed: Sealed = serde_json::from_value(model.clone()).unwrap();
        assert_eq!(typed.kind, Some(ProviderKind::Openai));
        assert_eq!(serde_json::to_value(&typed).unwrap(), model);
        let connector: Sealed = serde_json::from_value(example()).unwrap();
        assert_eq!(connector.kind, None);
        assert!(
            serde_json::to_value(&connector)
                .unwrap()
                .get("kind")
                .is_none()
        );
        for kind in ["azure", "Anthropic"] {
            let mut unknown = example();
            unknown["kind"] = kind.into();
            assert!(serde_json::from_value::<Sealed>(unknown).is_err(), "{kind}");
        }
    }

    #[test]
    fn a_sealed_credential_reads_its_example_and_refuses_unknown_fields() {
        let typed: Sealed = serde_json::from_value(example()).unwrap();
        assert_eq!(serde_json::to_value(&typed).unwrap(), example());
        let mut surprise = example();
        surprise["secret"] = "in clear".into();
        assert!(serde_json::from_value::<Sealed>(surprise).is_err());
    }

    #[test]
    fn the_declared_limits_are_the_constants() {
        let schema = serde_json::to_value(schemars::schema_for!(Sealed)).unwrap();
        let ciphertext = &schema["properties"]["ciphertext"];
        assert_eq!(
            ciphertext["maxLength"].as_u64(),
            u64::try_from(SEALED_MAX_BYTES).ok()
        );
        assert_eq!(
            schema["properties"]["format"]["const"],
            u64::from(SEALED_FORMAT)
        );
    }
}
