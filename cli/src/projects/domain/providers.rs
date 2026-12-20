//! The OIDC providers a project trusts, each an issuer with the platform's client id there, paired
//! from the command line in the order given, and each client's secret, which is only ever sealed.

use std::fmt;

use serde::Serialize;

use super::Refusal;

/// The most identity providers a project may trust.
pub const ISSUERS_MAX: usize = 8;
/// The longest issuer or client id the operation API accepts.
const PROVIDER_MAX_CHARS: usize = 255;
/// The one plain-http issuer the cli lets through: a provider on this machine, which only a platform
/// on one machine trusts; conductor decides.
const LOCAL_ISSUER: &str = "http://localhost";
/// The longest client secret read; a sealed one must fit the sealed format's 4 KiB.
const SECRET_MAX_BYTES: usize = 1024;

/// A provider as the operation API takes it: an `https://` issuer, or an `http://localhost` one,
/// and the platform's client id there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Provider {
    pub issuer: String,
    pub client_id: String,
}

/// Whether `text` holds no whitespace and no control character.
fn plain(text: &str) -> bool {
    !text
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
}

/// Whether `issuer` is an `https://` URL with a host, or one on `http://localhost`.
fn addressed(issuer: &str) -> bool {
    let local = issuer
        .strip_prefix(LOCAL_ISSUER)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/']));
    local
        || issuer
            .strip_prefix("https://")
            .is_some_and(|host| !host.is_empty())
}

impl Provider {
    pub fn parse(issuer: &str, client_id: &str) -> Result<Self, Refusal> {
        let issuer_valid =
            addressed(issuer) && issuer.chars().count() <= PROVIDER_MAX_CHARS && plain(issuer);
        if !issuer_valid {
            return Err(Refusal::Issuers);
        }
        let client_valid = !client_id.is_empty()
            && client_id.chars().count() <= PROVIDER_MAX_CHARS
            && plain(client_id);
        if !client_valid {
            return Err(Refusal::ClientId(client_id.chars().take(80).collect()));
        }
        Ok(Self {
            issuer: issuer.to_owned(),
            client_id: client_id.to_owned(),
        })
    }
}

/// Each `--oidc` issuer with the `--client-id` that follows it, from each option's values and their
/// positions among the arguments; anything but issuer, client id, issuer, client id… is refused.
pub fn pair(
    issuers: &[(usize, String)],
    client_ids: &[(usize, String)],
) -> Result<Vec<(String, String)>, Refusal> {
    let mut given: Vec<(usize, bool, &str)> = issuers
        .iter()
        .map(|(position, issuer)| (*position, true, issuer.as_str()))
        .chain(
            client_ids
                .iter()
                .map(|(position, id)| (*position, false, id.as_str())),
        )
        .collect();
    given.sort_unstable_by_key(|(position, _, _)| *position);
    let mut pairs = Vec::new();
    for chunk in given.chunks(2) {
        match chunk {
            [(_, true, issuer), (_, false, client_id)] => {
                pairs.push(((*issuer).to_owned(), (*client_id).to_owned()));
            }
            _ => return Err(Refusal::Pairs),
        }
    }
    Ok(pairs)
}

/// A provider's client secret, read once to be sealed and never shown: its `Debug` hides it, and it
/// cannot be copied.
pub struct ClientSecret(String);

impl ClientSecret {
    /// One line, without the spaces around it; never empty, never over 1 KiB, never a control
    /// character.
    pub fn parse(text: &str, issuer: &str) -> Result<Self, Refusal> {
        let secret = text.trim();
        let valid = !secret.is_empty()
            && secret.len() <= SECRET_MAX_BYTES
            && !secret.chars().any(char::is_control);
        if valid {
            Ok(Self(secret.to_owned()))
        } else {
            Err(Refusal::Secret(issuer.to_owned()))
        }
    }

    /// The secret's bytes, for the one sealer that seals it.
    pub fn expose(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Debug for ClientSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ClientSecret(hidden)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(list: &[(usize, &str)]) -> Vec<(usize, String)> {
        list.iter()
            .map(|(position, value)| (*position, (*value).to_owned()))
            .collect()
    }

    #[test]
    fn each_issuer_takes_the_client_id_that_follows_it() {
        let issuers = at(&[(3, "https://a.example"), (7, "https://b.example")]);
        let client_ids = at(&[(9, "b-client"), (5, "a-client")]);
        assert_eq!(
            pair(&issuers, &client_ids),
            Ok(vec![
                ("https://a.example".to_owned(), "a-client".to_owned()),
                ("https://b.example".to_owned(), "b-client".to_owned()),
            ])
        );
    }

    #[test]
    fn an_issuer_without_its_client_id_or_a_stray_client_id_is_refused() {
        let cases = [
            (at(&[(3, "https://a.example")]), at(&[])),
            (at(&[(5, "https://a.example")]), at(&[(3, "a-client")])),
            (
                at(&[(3, "https://a.example"), (5, "https://b.example")]),
                at(&[(7, "a-client"), (9, "b-client")]),
            ),
            (
                at(&[(3, "https://a.example")]),
                at(&[(5, "a-client"), (7, "b-client")]),
            ),
        ];
        for (issuers, client_ids) in cases {
            assert_eq!(
                pair(&issuers, &client_ids),
                Err(Refusal::Pairs),
                "{issuers:?}"
            );
        }
    }

    #[test]
    fn a_client_id_is_printable_without_whitespace() {
        let issuer = "https://a.example";
        assert!(Provider::parse(issuer, "xor.client-1").is_ok());
        for client_id in ["", "two words", "bell\u{7}", &"c".repeat(256)] {
            assert!(matches!(
                Provider::parse(issuer, client_id),
                Err(Refusal::ClientId(_))
            ));
        }
        assert_eq!(
            Provider::parse("http://a.example", "c"),
            Err(Refusal::Issuers)
        );
    }

    #[test]
    fn a_local_issuer_is_let_through_for_conductor_to_decide() {
        for issuer in ["http://localhost", "http://localhost:5556/dex"] {
            assert!(Provider::parse(issuer, "c").is_ok(), "{issuer}");
        }
        for issuer in [
            "http://localhost.evil.example",
            "http://localhostx",
            "http://127.0.0.1",
        ] {
            assert_eq!(
                Provider::parse(issuer, "c"),
                Err(Refusal::Issuers),
                "{issuer}"
            );
        }
    }

    #[test]
    fn a_secret_is_one_line_and_hidden_from_debug() {
        let issuer = "https://a.example";
        let secret = ClientSecret::parse("  s3cr3t-value\n", issuer).unwrap(); // betterleaks:allow -- a made-up secret of a test
        assert_eq!(secret.expose(), b"s3cr3t-value");
        assert_eq!(format!("{secret:?}"), "ClientSecret(hidden)");
        for text in ["", " \n", "a\u{0}b", &"s".repeat(1025)] {
            assert_eq!(
                ClientSecret::parse(text, issuer).unwrap_err(),
                Refusal::Secret(issuer.to_owned())
            );
        }
    }
}
