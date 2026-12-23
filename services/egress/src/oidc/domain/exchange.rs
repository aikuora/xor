//! A code exchange: what `conductor` gives, the client secret only egress opens, and the
//! authorization-code grant egress posts to the provider's token endpoint with them.

use std::fmt;

use protocol::RequestClaims;
use serde_json::{Map, Value};

use super::discovery::ClientAuth;

/// What `conductor` gives for one code exchange.
// It never derives `Debug`, so its code and verifier cannot be printed.
pub struct Exchange {
    pub project_id: String,
    pub issuer: String,
    pub client_id: String,
    pub code: String,
    pub verifier: String,
    pub redirect_uri: String,
    /// The request `conductor` signed for this exchange.
    pub request: String,
}

impl Exchange {
    /// Whether `claims` name this exchange: its project and issuer.
    #[must_use]
    pub fn is_named_by(&self, claims: &RequestClaims) -> bool {
        claims.project_id == self.project_id
            && claims.oidc().is_some_and(|oidc| oidc.issuer == self.issuer)
    }

    /// Whether every value is within what the contract declares: a UUID project, each text within
    /// its limits, and a verifier of the length RFC 7636 allows.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let within =
            |text: &str, least: usize, most: usize| (least..=most).contains(&text.chars().count());
        protocol::is_uuid(&self.project_id)
            && within(&self.issuer, 1, protocol::ISSUER_MAX_CHARS)
            && within(&self.client_id, 1, protocol::CLIENT_ID_MAX_CHARS)
            && within(&self.code, 1, protocol::CODE_MAX_CHARS)
            && within(
                &self.verifier,
                protocol::VERIFIER_MIN_CHARS,
                protocol::VERIFIER_MAX_CHARS,
            )
            && within(&self.redirect_uri, 1, protocol::REDIRECT_URI_MAX_CHARS)
    }
}

/// A project's client secret for one provider, which never shows itself in a debug form.
#[derive(Clone, PartialEq, Eq)]
pub struct ClientSecret(String);

impl ClientSecret {
    #[must_use]
    pub fn new(secret: String) -> Option<Self> {
        (!secret.is_empty()).then_some(Self(secret))
    }

    /// Whether `text` holds the secret, raw, as JSON escapes it, or form-encoded.
    fn is_in(&self, text: &str) -> bool {
        let escaped = Value::from(self.0.as_str()).to_string();
        let escaped = escaped.trim_matches('"');
        text.contains(&self.0) || text.contains(escaped) || text.contains(&encoded(&self.0))
    }
}

impl fmt::Debug for ClientSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ClientSecret(hidden)")
    }
}

/// The authorization-code grant's form, and the client's id and secret when it authenticates with
/// HTTP Basic, which `link` form-encodes into the pair as RFC 6749, section 2.3.1, says. It holds
/// the secret, so it never shows itself in a debug form.
pub struct Grant {
    pub fields: Vec<(&'static str, String)>,
    pub basic: Option<(String, String)>,
}

impl Grant {
    /// The grant of `exchange`, authenticated with `secret` as `auth` says.
    #[must_use]
    pub fn new(exchange: &Exchange, secret: &ClientSecret, auth: ClientAuth) -> Self {
        let mut fields = vec![
            ("grant_type", "authorization_code".to_owned()),
            ("code", exchange.code.clone()),
            ("redirect_uri", exchange.redirect_uri.clone()),
            ("code_verifier", exchange.verifier.clone()),
        ];
        let basic = match auth {
            ClientAuth::Basic => Some((exchange.client_id.clone(), secret.0.clone())),
            ClientAuth::Post => {
                fields.push(("client_id", exchange.client_id.clone()));
                fields.push(("client_secret", secret.0.clone()));
                None
            }
        };
        Self { fields, basic }
    }
}

impl fmt::Debug for Grant {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Grant(hidden)")
    }
}

/// `text` as `application/x-www-form-urlencoded` writes it, so a secret echoed in that form is
/// found too: every byte but ASCII letters, digits and `*-._` as `%XX`, and a space as `+`.
fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b' ' => "+".to_owned(),
            b'*' | b'-' | b'.' | b'_' => char::from(byte).to_string(),
            _ if byte.is_ascii_alphanumeric() => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// The provider's token response, unless it holds the client secret in any form, so the secret
/// never leaves egress even when a provider echoes it.
#[must_use]
pub fn token(response: Map<String, Value>, secret: &ClientSecret) -> Option<Map<String, Value>> {
    let written = serde_json::to_string(&response).ok()?;
    (!secret.is_in(&written)).then_some(response)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn exchange() -> Exchange {
        Exchange {
            project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
            issuer: "https://accounts.example".to_owned(),
            client_id: "xor console".to_owned(),
            code: "the-code".to_owned(),
            verifier: "v".repeat(43),
            redirect_uri: "https://xor.example/callback".to_owned(),
            request: protocol::SIGNED_REQUEST_EXAMPLE.to_owned(),
        }
    }

    fn secret() -> ClientSecret {
        ClientSecret::new("s3cr3t/with+odd&chars\"".to_owned()).unwrap()
    }

    fn field<'a>(grant: &'a Grant, name: &str) -> Option<&'a str> {
        grant
            .fields
            .iter()
            .find(|(field, _)| *field == name)
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn a_text_is_form_encoded_as_a_form_writes_it() {
        assert_eq!(
            encoded("a b/c+d&e=\"é*-._~"),
            "a+b%2Fc%2Bd%26e%3D%22%C3%A9*-._%7E"
        );
    }

    #[test]
    fn a_basic_grant_carries_the_id_and_secret_for_the_pair() {
        let grant = Grant::new(&exchange(), &secret(), ClientAuth::Basic);
        assert_eq!(
            grant.basic,
            Some((
                "xor console".to_owned(),
                "s3cr3t/with+odd&chars\"".to_owned()
            ))
        );
        assert_eq!(field(&grant, "grant_type"), Some("authorization_code"));
        assert_eq!(field(&grant, "code"), Some("the-code"));
        assert_eq!(
            field(&grant, "redirect_uri"),
            Some("https://xor.example/callback")
        );
        assert_eq!(
            field(&grant, "code_verifier"),
            Some("v".repeat(43).as_str())
        );
        assert_eq!(field(&grant, "client_secret"), None);
        assert_eq!(field(&grant, "client_id"), None);
    }

    #[test]
    fn a_post_grant_carries_the_id_and_secret_in_its_form() {
        let grant = Grant::new(&exchange(), &secret(), ClientAuth::Post);
        assert_eq!(grant.basic, None);
        assert_eq!(field(&grant, "client_id"), Some("xor console"));
        assert_eq!(
            field(&grant, "client_secret"),
            Some("s3cr3t/with+odd&chars\"")
        );
    }

    #[test]
    fn a_token_response_holding_the_secret_is_refused() {
        let object = |value: Value| match value {
            Value::Object(map) => map,
            _ => unreachable!(),
        };
        let clean = object(json!({"id_token": "t", "expires_in": 60}));
        assert_eq!(token(clean.clone(), &secret()), Some(clean));
        for echoed in [
            json!({"echo": "s3cr3t/with+odd&chars\""}),
            json!({"echo": "prefix s3cr3t%2Fwith%2Bodd%26chars%22"}),
            json!({"nested": {"deep": ["s3cr3t/with+odd&chars\""]}}),
        ] {
            assert_eq!(token(object(echoed.clone()), &secret()), None, "{echoed}");
        }
    }

    #[test]
    fn an_exchange_is_valid_only_within_its_limits() {
        assert!(exchange().is_valid());
        let changes: [fn(&mut Exchange); 5] = [
            |found| found.project_id = "not-a-uuid".to_owned(),
            |found| found.client_id = String::new(),
            |found| found.verifier = "v".repeat(42),
            |found| found.verifier = "v".repeat(129),
            |found| found.code = "c".repeat(2049),
        ];
        for change in changes {
            let mut other = exchange();
            change(&mut other);
            assert!(!other.is_valid());
        }
    }

    #[test]
    fn a_secret_and_a_grant_hide_themselves() {
        assert_eq!(format!("{:?}", secret()), "ClientSecret(hidden)");
        let grant = Grant::new(&exchange(), &secret(), ClientAuth::Post);
        assert_eq!(format!("{grant:?}"), "Grant(hidden)");
        assert!(ClientSecret::new(String::new()).is_none());
    }
}
