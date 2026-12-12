//! The forms a credential can take when an external system echoes it back: raw, base64 (standard
//! or URL-safe, alone or inside a longer encoded text such as a Basic pair), percent-encoded and
//! form-encoded. An error address carries the key raw or percent-encoded, so it needs no form of
//! its own.

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// A form shorter than this is not struck, so a short key's base64 does not erase ordinary text.
const SHORTEST_FORM: usize = 4;

/// Every form of `secret`, longest first, so a longer form is struck before a part of it.
pub fn forms(secret: &str) -> Vec<String> {
    let bytes = secret.as_bytes();
    let mut found = vec![
        secret.to_owned(),
        percent(bytes, false, b"0123456789ABCDEF"),
        percent(bytes, false, b"0123456789abcdef"),
        percent(bytes, true, b"0123456789ABCDEF"),
    ];
    for offset in 0..3 {
        let standard = base64_inside(bytes, offset);
        found.push(standard.replace('+', "-").replace('/', "_"));
        found.push(standard);
    }
    found.retain(|form| form == secret || form.len() >= SHORTEST_FORM);
    found.sort_by_key(|form| std::cmp::Reverse(form.len()));
    found.dedup();
    found
}

/// The part of the base64 of a text that holds `bytes` after `offset` other bytes, made only of the
/// groups of three bytes that lie wholly inside `bytes`, so it is the same whatever surrounds them.
/// At most two bytes at each end of the key stay visible, which does not reveal it.
fn base64_inside(bytes: &[u8], offset: usize) -> String {
    let first = offset.div_ceil(3) * 3 - offset;
    let whole = bytes.len().saturating_sub(first) / 3 * 3;
    bytes
        .get(first..first + whole)
        .map_or_else(String::new, base64)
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
