//! The forms a credential can take when an external system echoes it back: raw, raw in JSON that
//! escapes `/`, base64 (standard or URL-safe, alone or inside a longer encoded text such as a Basic
//! pair), percent-encoded and form-encoded. An error address carries the key raw or
//! percent-encoded, so it needs no form of its own.

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// A form shorter than this is not struck, so a short key's base64 does not erase ordinary text.
const SHORTEST_FORM: usize = 4;

/// Every form of `secret`, longest first, so a longer form is struck before a part of it.
pub fn forms(secret: &str) -> Vec<String> {
    let bytes = secret.as_bytes();
    let mut found = vec![
        secret.to_owned(),
        secret.replace('/', "\\/"),
        percent(bytes, false, b"0123456789ABCDEF"),
        percent(bytes, false, b"0123456789abcdef"),
        percent(bytes, true, b"0123456789ABCDEF"),
        percent(bytes, true, b"0123456789abcdef"),
    ];
    for offset in 0..3 {
        let standard = base64_inside(bytes, offset);
        found.push(standard.replace('+', "-").replace('/', "_"));
        found.push(standard);
    }
    found.retain(|form| form == secret || form.len() >= SHORTEST_FORM);
    found.sort_by(|one, other| other.len().cmp(&one.len()).then_with(|| one.cmp(other)));
    found.dedup();
    found
}

/// The part of the base64 of a text that holds `bytes` after `offset` other bytes: the characters
/// whose six bits all come from `bytes`, so it is the same whatever surrounds them. Only the
/// character at each end that mixes the key's bits with its neighbours' stays, at most 4 of the
/// key's bits at each end.
fn base64_inside(bytes: &[u8], offset: usize) -> String {
    let mut text = vec![0; offset];
    text.extend_from_slice(bytes);
    let first = (8 * offset).div_ceil(6);
    let last = 8 * text.len() / 6;
    base64(&text)
        .get(first..last)
        .unwrap_or_default()
        .to_owned()
}

/// Standard base64 without padding.
fn base64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let byte = |index: usize| usize::from(chunk.get(index).copied().unwrap_or(0));
        let group = (byte(0) << 16) | (byte(1) << 8) | byte(2);
        for sextet in 0..=chunk.len() {
            text.push(char::from(BASE64[(group >> (18 - 6 * sextet)) & 63]));
        }
    }
    text
}

/// `bytes` with every byte but the unreserved ones as `%XX` in `digits`; a space is `+` when
/// `plus_for_space`, as in a form.
fn percent(bytes: &[u8], plus_for_space: bool, digits: &[u8; 16]) -> String {
    let mut text = String::with_capacity(bytes.len() * 3);
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            text.push(char::from(byte));
        } else if byte == b' ' && plus_for_space {
            text.push('+');
        } else {
            text.push('%');
            text.push(char::from(digits[usize::from(byte >> 4)]));
            text.push(char::from(digits[usize::from(byte & 15)]));
        }
    }
    text
}
