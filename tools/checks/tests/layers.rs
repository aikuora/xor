//! The layers check: inside a unit's module, `domain` uses no other layer and does no I/O, and
//! no module reaches into another module's layers.

mod common;

use anyhow::Result;
use common::{Expected, assert_fails, assert_passes};

const CHECK: &str = "layers";

#[test]
fn passes_when_modules_meet_through_their_public_interface() -> Result<()> {
    assert_passes(CHECK, "pass")
}

#[test]
fn fails_when_domain_uses_adapters() -> Result<()> {
    assert_fails(
        CHECK,
        "fail-domain-uses-adapters",
        &Expected {
            rule: CHECK,
            path: Some("services/sample/src/orders/domain/mod.rs"),
            line: Some(1),
            mentions: Some("may not use `adapters`"),
        },
    )
}

#[test]
fn fails_when_domain_does_io() -> Result<()> {
    assert_fails(
        CHECK,
        "fail-domain-does-io",
        &Expected {
            rule: CHECK,
            path: Some("services/sample/src/orders/domain/mod.rs"),
            line: Some(4),
            mentions: Some("does I/O"),
        },
    )
}

#[test]
fn fails_when_a_module_reaches_into_another_modules_layer() -> Result<()> {
    assert_fails(
        CHECK,
        "fail-module-reaches-another-modules-layer",
        &Expected {
            rule: CHECK,
            path: Some("services/sample/src/orders/adapters/mod.rs"),
            line: Some(2),
            mentions: Some("another module"),
        },
    )
}
