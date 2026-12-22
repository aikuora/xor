//! The fingerprint of a model call: one hash of the tools it offers, one of its instructions and
//! one per message, in order, so whoever keeps it beside two calls sees which part changed, such as
//! when a turn read nothing from its provider's cache.
//!
//! Each hash is SHA-256, in lowercase hex, of the JSON of its part alone, written with its keys
//! sorted, so a part's hash never depends on the parts around it, on the build or on the process.
//! It hashes what `conductor` asks, never what a provider is sent, so every wire fingerprints a call
//! alike. Accepted risk: the hash of a very short message is found by hashing candidates; a
//! fingerprint exists to compare, never to hide, and the record that keeps it keeps the answer too.

use std::fmt::Write as _;

use protocol::{Fingerprint, ModelCall};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

/// The fingerprint of `call`.
#[must_use]
pub fn fingerprint(call: &ModelCall) -> Fingerprint {
    let tools = call
        .tools
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "input": tool.input_schema,
            })
        })
        .collect();
    Fingerprint {
        tools: hashed(&Value::Array(tools)),
        instructions: hashed(&json!(call.instructions)),
        messages: call
            .messages
            .iter()
            .map(|message| hashed(&serde_json::to_value(message).unwrap_or(Value::Null)))
            .collect(),
    }
}

/// The SHA-256 of `value`'s JSON, in lowercase hex.
fn hashed(value: &Value) -> String {
    Sha256::digest(value.to_string().as_bytes()).iter().fold(
        String::with_capacity(64),
        |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(messages: Value) -> ModelCall {
        let mut call = json!({"instructions": "Be brief.", "tools": [], "output": 1024});
        call["messages"] = messages;
        serde_json::from_value(call).unwrap()
    }

    #[test]
    fn each_part_is_hashed_alone_so_only_the_part_that_changed_differs() {
        let hello = json!({"role": "user", "text": "hello"});
        let one = fingerprint(&call(json!([hello])));
        let two = fingerprint(&call(json!([hello, {"role": "user", "text": "again"}])));
        assert_eq!(one.messages[0], two.messages[0]);
        assert_eq!((one.tools, one.instructions), (two.tools, two.instructions));
        assert_eq!(two.messages.len(), 2);
    }

    #[test]
    fn a_hash_is_the_sha_256_of_the_part_s_json_in_lowercase_hex() {
        // The SHA-256 of `"abc"` with its quotes, the JSON of the string abc.
        assert_eq!(
            hashed(&json!("abc")),
            "6cc43f858fbb763301637b5af970e2a46b46f461f27e5a0f41e009c59b827b25"
        );
    }
}
