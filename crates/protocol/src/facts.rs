//! A call's facts in canonical form: its body read as a JSON object whose every field is a fact its
//! endpoint declares, with each key once at every depth and each number in its shortest form,
//! written again with its keys sorted and no space. Two bodies of the same facts are then the same
//! text, and a fact written another way, such as `1.8e2` for `180` or a key given twice so that two
//! readers see two values, is refused rather than read as some value, as is an integer some readers
//! round, such as one that JavaScript shows the person approving it as another. `conductor` keeps a
//! step's facts in this form, and `egress` reads the body it is given with the same rules, so the
//! two never read one body two ways.

use std::collections::BTreeSet;
use std::fmt;

use serde::Deserialize;
use serde::de::{Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;

/// How deep a fact's value may nest arrays and objects.
const DEPTH_MAX: usize = 32;
/// The largest magnitude of an integer every reader of JSON keeps exactly and apart from its
/// neighbours, 2^53 - 1, as I-JSON (RFC 7493, section 2.2) bounds it: an integer beyond it is
/// refused, and an integral number written with a fraction or an exponent up to it has a shorter
/// form without them.
const EXACT_MAX: u64 = (1 << 53) - 1;
#[expect(
    clippy::cast_precision_loss,
    reason = "2^53 - 1 needs 53 bits, as many as a float's significand holds exactly"
)]
const EXACT_MAX_FLOAT: f64 = EXACT_MAX as f64;

/// Why a body is not a call's facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FactsError {
    #[error("the call's body is not JSON")]
    NotJson,
    #[error("the call's body is not a JSON object of its facts")]
    NotAnObject,
    #[error("the call's body has a field no fact of its endpoint declares")]
    Undeclared,
    #[error("the call's body has a key twice")]
    Duplicate,
    #[error("the call's body has a number not in its shortest form")]
    NotShortest,
    #[error(
        "the call's body has an integer beyond 2^53 - 1 in magnitude, which not every reader keeps exactly"
    )]
    Inexact,
    #[error("the call's body nests deeper than its facts may")]
    TooDeep,
}

/// The facts of `body`, in canonical form; an empty body has none, and is the empty text. Each
/// field must be one of `declared`, the facts the endpoint declares in the body; with no
/// declaration, as for a Grant a fixture keeps without one, any field is a fact.
///
/// # Errors
///
/// When `body` is not a JSON object of its facts: not JSON, not an object, with a field `declared`
/// lacks, a key given twice, a number not in its shortest form, or nested too deep.
pub fn canonical(body: &str, declared: Option<&BTreeSet<String>>) -> Result<String, FactsError> {
    if body.is_empty() {
        return Ok(String::new());
    }
    let raw: &RawValue = serde_json::from_str(body).map_err(|_| FactsError::NotJson)?;
    if !raw.get().starts_with('{') {
        return Err(FactsError::NotAnObject);
    }
    let fields = entries(raw.get())?;
    if let Some(declared) = declared
        && !fields.iter().all(|(name, _)| declared.contains(name))
    {
        return Err(FactsError::Undeclared);
    }
    let mut canonical = String::with_capacity(body.len());
    write_object(fields, &mut canonical, 1)?;
    Ok(canonical)
}

/// The fields of the object `text`, in the order written, a key given twice kept twice.
fn entries(text: &str) -> Result<Vec<(String, &RawValue)>, FactsError> {
    serde_json::from_str::<Entries<'_>>(text)
        .map(|entries| entries.0)
        .map_err(|_| FactsError::NotJson)
}

/// An object's fields as written.
struct Entries<'a>(Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for Entries<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(EntriesVisitor)
    }
}

struct EntriesVisitor;

impl<'de> Visitor<'de> for EntriesVisitor {
    type Value = Entries<'de>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut fields = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            fields.push((key, map.next_value::<&'de RawValue>()?));
        }
        Ok(Entries(fields))
    }
}

/// Writes the value `raw` in canonical form, at `depth`.
fn write(raw: &RawValue, canonical: &mut String, depth: usize) -> Result<(), FactsError> {
    if depth > DEPTH_MAX {
        return Err(FactsError::TooDeep);
    }
    let text = raw.get();
    match text.as_bytes().first() {
        Some(b'{') => write_object(entries(text)?, canonical, depth + 1),
        Some(b'[') => write_array(text, canonical, depth + 1),
        Some(b'"') => {
            let string: String = serde_json::from_str(text).map_err(|_| FactsError::NotJson)?;
            canonical.push_str(&quoted(&string));
            Ok(())
        }
        Some(b't' | b'f' | b'n') => {
            canonical.push_str(text);
            Ok(())
        }
        _ => {
            canonical.push_str(shortest(text)?);
            Ok(())
        }
    }
}

/// Writes the array `text` with each item in canonical form, in its order.
fn write_array(text: &str, canonical: &mut String, depth: usize) -> Result<(), FactsError> {
    let items: Vec<&RawValue> = serde_json::from_str(text).map_err(|_| FactsError::NotJson)?;
    canonical.push('[');
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            canonical.push(',');
        }
        write(item, canonical, depth)?;
    }
    canonical.push(']');
    Ok(())
}

/// Writes an object of `fields` with its keys sorted; a key given twice is refused, however it was
/// escaped.
fn write_object(
    mut fields: Vec<(String, &RawValue)>,
    canonical: &mut String,
    depth: usize,
) -> Result<(), FactsError> {
    fields.sort_by(|(one, _), (other, _)| one.cmp(other));
    if fields.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(FactsError::Duplicate);
    }
    canonical.push('{');
    for (index, (key, value)) in fields.into_iter().enumerate() {
        if index > 0 {
            canonical.push(',');
        }
        canonical.push_str(&quoted(&key));
        canonical.push(':');
        write(value, canonical, depth)?;
    }
    canonical.push('}');
    Ok(())
}

/// `text` as a JSON string, escaped as `serde_json` escapes it.
fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// The number `text`, if it is written in its shortest form: an integer in digits alone, up to
/// `EXACT_MAX` in magnitude, any other number as the shortest decimal that reads back to it, spelled
/// one way, as `1.5`, `1e-7` and `1e+300`.
fn shortest(text: &str) -> Result<&str, FactsError> {
    let number: serde_json::Number = serde_json::from_str(text).map_err(|_| FactsError::NotJson)?;
    if inexact(text, &number) {
        return Err(FactsError::Inexact);
    }
    let written = match number.as_f64().filter(|_| number.is_f64()) {
        Some(float) if float.fract() == 0.0 && float.abs() <= EXACT_MAX_FLOAT => {
            return Err(FactsError::NotShortest);
        }
        Some(float) => serde_json::Value::from(float).to_string(),
        None => number.to_string(),
    };
    if written == text {
        Ok(text)
    } else {
        Err(FactsError::NotShortest)
    }
}

/// Whether `number`, written as `text`, is an integer beyond `EXACT_MAX` in magnitude; digits past
/// what 64 bits hold are read as a float, and `-0` as the float it is.
fn inexact(text: &str, number: &serde_json::Number) -> bool {
    if let Some(magnitude) = number
        .as_u64()
        .or_else(|| number.as_i64().map(i64::unsigned_abs))
    {
        return magnitude > EXACT_MAX;
    }
    let in_digits = text
        .trim_start_matches('-')
        .bytes()
        .all(|byte| byte.is_ascii_digit());
    in_digits
        && number
            .as_f64()
            .is_some_and(|float| float.abs() > EXACT_MAX_FLOAT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn the_same_facts_written_apart_are_one_text() {
        let facts = declared(&["text", "amount", "tags"]);
        let written = r#"{"amount":180,"tags":["a",{"b":1.5}],"text":"hello"}"#;
        for body in [
            written,
            r#"{ "text": "hello", "tags": ["a", {"b": 1.5}], "amount": 180 }"#,
            r#"{"text":"hello","amount":180,"tags":["a",{"b":1.5}]}"#,
        ] {
            assert_eq!(
                canonical(body, Some(&facts)).as_deref(),
                Ok(written),
                "{body}"
            );
        }
        assert_eq!(canonical("", Some(&facts)), Ok(String::new()));
        assert_eq!(canonical("{}", Some(&facts)).as_deref(), Ok("{}"));
    }

    /// External calls attack 1, in part: an approved value written another way is refused, not
    /// read as that value.
    #[test]
    fn a_number_written_another_way_or_a_key_given_twice_is_refused() {
        let facts = declared(&["amount", "text"]);
        for (body, refused) in [
            (r#"{"amount":1.8e2}"#, FactsError::NotShortest),
            (r#"{"amount":180.0}"#, FactsError::NotShortest),
            (r#"{"amount":1.50}"#, FactsError::NotShortest),
            (r#"{"amount":15e-1}"#, FactsError::NotShortest),
            (r#"{"amount":-0}"#, FactsError::NotShortest),
            (r#"{"amount":1E2}"#, FactsError::NotShortest),
            (r#"{"amount":1e300}"#, FactsError::NotShortest),
            (r#"{"text":"a","text":"b"}"#, FactsError::Duplicate),
            (r#"{"text":"a","text":"b"}"#, FactsError::Duplicate),
            (r#"{"amount":{"x":1,"x":2}}"#, FactsError::Duplicate),
            (r#"{"amount":[{"x":1.8e2}]}"#, FactsError::NotShortest),
        ] {
            assert_eq!(canonical(body, Some(&facts)), Err(refused), "{body}");
        }
        for kept in [
            r#"{"amount":180}"#,
            r#"{"amount":-12}"#,
            r#"{"amount":1.5}"#,
            r#"{"amount":1e-7}"#,
            r#"{"amount":1e+300}"#,
        ] {
            assert_eq!(canonical(kept, Some(&facts)).as_deref(), Ok(kept));
        }
    }

    /// External calls attack 1, in part: an integer some readers round, as JavaScript shows
    /// `12345678901234567` as `12345678901234568`, is refused, so the person never approves a value
    /// other than the one that leaves; each integer up to 2^53 - 1 is kept.
    #[test]
    fn an_integer_beyond_what_every_reader_keeps_exactly_is_refused() {
        let facts = declared(&["account"]);
        for body in [
            r#"{"account":12345678901234567}"#,
            r#"{"account":9007199254740992}"#,
            r#"{"account":-9007199254740992}"#,
            r#"{"account":18446744073709551615}"#,
            r#"{"account":-9223372036854775808}"#,
            r#"{"account":123456789012345678901234567890}"#,
            r#"{"account":[{"id":12345678901234567}]}"#,
        ] {
            assert_eq!(
                canonical(body, Some(&facts)),
                Err(FactsError::Inexact),
                "{body}"
            );
        }
        for kept in [
            r#"{"account":9007199254740991}"#,
            r#"{"account":-9007199254740991}"#,
            r#"{"account":0}"#,
        ] {
            assert_eq!(canonical(kept, Some(&facts)).as_deref(), Ok(kept));
        }
        assert_eq!(
            canonical(r#"{"account":9007199254740991.0}"#, Some(&facts)),
            Err(FactsError::NotShortest)
        );
    }

    /// External calls attack 3, in part: a field no fact declares is refused, a header's name
    /// among them; a fixture's Grant, kept with no declaration, takes any field as a fact.
    #[test]
    fn a_field_no_fact_declares_is_refused() {
        let facts = declared(&["text"]);
        for body in [
            r#"{"text":"hello","Authorization":"Bearer stolen"}"#,
            r#"{"Text":"hello"}"#,
            r#"{"te.xt":"hello"}"#,
        ] {
            assert_eq!(
                canonical(body, Some(&facts)),
                Err(FactsError::Undeclared),
                "{body}"
            );
        }
        assert_eq!(
            canonical(r#"{"anything":1}"#, None).as_deref(),
            Ok(r#"{"anything":1}"#)
        );
    }

    #[test]
    fn a_body_that_is_not_an_object_of_facts_is_refused() {
        for (body, refused) in [
            ("hello", FactsError::NotJson),
            (r#"{"text":"a"} trailing"#, FactsError::NotJson),
            ("[1]", FactsError::NotAnObject),
            (r#""text""#, FactsError::NotAnObject),
            ("180", FactsError::NotAnObject),
        ] {
            assert_eq!(canonical(body, None), Err(refused), "{body}");
        }
        let deep = format!(r#"{{"a":{}1{}}}"#, "[".repeat(40), "]".repeat(40));
        assert_eq!(canonical(&deep, None), Err(FactsError::TooDeep));
    }
}
