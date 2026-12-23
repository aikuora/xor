//! A governance client's sign-in, without I/O: what its request must carry, the one-time code it
//! gets back, the PKCE check of its verifier (RFC 7636, S256), the form it trades the code with
//! (RFC 6749, section 4.1.3), and the audience of the governance token it gets.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

use super::tokens::{field, only};

/// The longest `state` a client may send.
pub const STATE_MAX_CHARS: usize = 256;
/// How long a one-time code may be traded, in seconds.
pub const CODE_SECONDS: u32 = 60;
/// The one grant the code trade takes.
pub const CODE_GRANT: &str = "authorization_code";
/// How long an S256 challenge is: a SHA-256 in base64url, without padding.
const CHALLENGE_CHARS: usize = 43;
/// How long a verifier may be (RFC 7636, section 4.1).
const VERIFIER_CHARS: std::ops::RangeInclusive<usize> = 43..=128;

/// Whether `state` is one a client may send: 1 to 256 visible ASCII characters.
pub fn is_state(state: &str) -> bool {
    (1..=STATE_MAX_CHARS).contains(&state.len())
        && state.bytes().all(|byte| byte.is_ascii_graphic())
}

/// Whether `text` is an S256 challenge: a SHA-256 in base64url, without padding.
pub fn is_challenge(text: &str) -> bool {
    text.len() == CHALLENGE_CHARS
        && URL_SAFE_NO_PAD
            .decode(text)
            .is_ok_and(|hash| hash.len() == 32)
}

/// The S256 challenge of `verifier`, once it is a verifier: 43 to 128 of the characters RFC 7636
/// allows.
pub fn challenge_of(verifier: &str) -> Option<String> {
    let unreserved = verifier
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~'));
    (unreserved && VERIFIER_CHARS.contains(&verifier.len()))
        .then(|| URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())))
}

/// A governance token's audience: the project's governance API.
pub fn governance_audience(origin: &str, project: &str) -> String {
    format!("{origin}/v1/projects/{project}/governance")
}

/// What a code trade's form asks: the code, the redirect address and client it was sent to, and
/// the challenge of the verifier it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeGrant<'a> {
    pub code: &'a str,
    pub redirect_uri: &'a str,
    pub client_id: &'a str,
    pub challenge: String,
}

/// The code trade a form asks, once it is RFC 6749's with nothing else: the grant, the code, the
/// redirect address, the client and a verifier, each once.
pub fn code_grant(fields: &[(String, String)]) -> Option<CodeGrant<'_>> {
    let names = [
        "grant_type",
        "code",
        "redirect_uri",
        "client_id",
        "code_verifier",
    ];
    only(fields, &names).ok()?;
    let one = |name| {
        field(fields, name)
            .ok()
            .flatten()
            .filter(|value| !value.is_empty())
    };
    (one("grant_type")? == CODE_GRANT).then_some(())?;
    Some(CodeGrant {
        code: one("code")?,
        redirect_uri: one("redirect_uri")?,
        client_id: one("client_id")?,
        challenge: challenge_of(one("code_verifier")?)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

    #[test]
    fn a_verifier_is_checked_by_its_s256_challenge() {
        assert_eq!(challenge_of(VERIFIER).as_deref(), Some(CHALLENGE));
        assert!(is_challenge(CHALLENGE));
        let long = "a".repeat(129);
        let unreserved = format!("{}!", "a".repeat(43));
        for refused in ["short", long.as_str(), unreserved.as_str()] {
            assert_eq!(challenge_of(refused), None, "{refused}");
        }
        assert!(!is_challenge("too-short"));
        assert!(!is_challenge(&format!("{}=", &CHALLENGE[..42])));
    }

    #[test]
    fn a_state_is_1_to_256_visible_characters() {
        assert!(is_state("af0ifjsldkj"));
        assert!(is_state(&"s".repeat(256)));
        for refused in [String::new(), "s".repeat(257), "with space".to_owned()] {
            assert!(!is_state(&refused), "{refused:?}");
        }
    }

    #[test]
    fn a_code_trade_is_rfc_6749s_form_with_nothing_else() {
        let pairs = |extra: &[(&str, &str)]| -> Vec<(String, String)> {
            let mut fields = vec![
                ("grant_type", CODE_GRANT),
                ("code", "a-code"),
                ("redirect_uri", "http://127.0.0.1/callback"),
                ("client_id", "xor-cli"),
                ("code_verifier", VERIFIER),
            ];
            fields.extend_from_slice(extra);
            fields
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect()
        };
        let fields = pairs(&[]);
        let grant = code_grant(&fields).unwrap();
        assert_eq!((grant.code, grant.client_id), ("a-code", "xor-cli"));
        assert_eq!(grant.challenge, CHALLENGE);
        for extra in [
            [("code", "again")],
            [("scope", "openid")],
            [("grant_type", "implicit")],
        ] {
            assert_eq!(code_grant(&pairs(&extra)), None, "{extra:?}");
        }
        assert_eq!(code_grant(&fields[1..]), None);
    }
}
