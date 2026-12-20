//! The sealed credential format, a published contract whose provider is `vault`:
//! `contracts/external/sealed.schema.json` is generated from `Sealed`. A credential is sealed with
//! HPKE in base mode, DHKEM(X25519, HKDF-SHA256), HKDF-SHA256 and AES-128-GCM, for a project's
//! public key, with the `info` of `sealed_info` and an empty AAD, so bytes sealed for another
//! project, purpose, name or ticket do not open. Every byte string is unpadded base64url.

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

/// What a sealed credential is for: a connector's credential, or a project's OIDC client secret,
/// named by its issuer.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, utoipa::ToSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum Purpose {
    Connector,
    OidcClient,
}

impl Purpose {
    /// The purpose as the format writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connector => "connector",
            Self::OidcClient => "oidc-client",
        }
    }

    /// The purpose the format writes as `text`, if any.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Connector, Self::OidcClient]
            .into_iter()
            .find(|purpose| purpose.as_str() == text)
    }
}

/// A credential sealed for one project's key, for one purpose and name, with a ticket used once.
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
/// `{format, project, purpose, name, ticket}`, as UTF-8 bytes, with its keys in lexicographic order
/// (`format`, `name`, `project`, `purpose`, `ticket`) and no whitespace; `format` is the number
/// `SEALED_FORMAT`, and each other value a JSON string, escaped as `JSON.stringify` and
/// `serde_json` both escape it. `project` and `ticket` are lowercase UUIDs, `purpose` is
/// `connector` or `oidc-client`, and `name` is the connector's name or the provider's issuer.
#[must_use]
pub fn sealed_info(project: &str, purpose: Purpose, name: &str, ticket: &str) -> Vec<u8> {
    let text = |value: &str| Value::from(value).to_string();
    format!(
        r#"{{"format":{SEALED_FORMAT},"name":{},"project":{},"purpose":{},"ticket":{}}}"#,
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
        let info = sealed_info(PROJECT, Purpose::Connector, "notes", TICKET);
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
    fn each_purpose_reads_and_writes_as_the_format_names_it() {
        for (purpose, text) in [
            (Purpose::Connector, "connector"),
            (Purpose::OidcClient, "oidc-client"),
        ] {
            assert_eq!(purpose.as_str(), text);
            assert_eq!(Purpose::parse(text), Some(purpose));
            assert_eq!(serde_json::to_value(purpose).unwrap(), text);
        }
        assert_eq!(Purpose::parse("model"), None);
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
