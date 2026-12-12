use std::collections::BTreeSet;

use super::{judge, place};

fn modules() -> BTreeSet<String> {
    ["runs", "governance"].map(str::to_owned).into()
}

fn rules(relative: &str, code: &str) -> Vec<String> {
    judge(relative, code, &modules())
        .into_iter()
        .map(|violation| format!("{}: {}", violation.line, violation.message))
        .collect()
}

#[test]
fn a_file_outside_a_layer_folder_has_no_place() {
    assert!(place("services/conductor/src/main.rs").is_none());
    assert!(place("services/conductor/src/runs/mod.rs").is_none());
    assert!(place("tools/checks/src/runs/domain/mod.rs").is_none());
    let found = place("services/conductor/src/runs/adapters/http.rs").unwrap();
    assert_eq!(found.path, ["runs", "adapters", "http"]);
}

#[test]
fn allowed_uses_pass() {
    let application = "use super::{domain::A, ports::B};\nuse crate::governance::Grant;\n";
    assert_eq!(
        rules("services/u/src/runs/application/mod.rs", application),
        Vec::<String>::new()
    );
    let adapter = "use super::super::application::run;\nuse sqlx::PgPool;\n";
    assert_eq!(
        rules("services/u/src/runs/adapters/pg.rs", adapter),
        Vec::<String>::new()
    );
    let domain = "use crate::ids::RunId;\nuse serde_json::Value;\n";
    assert_eq!(
        rules("services/u/src/runs/domain/mod.rs", domain),
        Vec::<String>::new()
    );
}

#[test]
fn domain_uses_no_other_layer_and_no_io() {
    let found = rules(
        "services/u/src/runs/domain/mod.rs",
        "use super::ports::Store;\nfn now() { std::time::SystemTime::now(); }\nuse tokio::fs;\n",
    );
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found[0].starts_with("1: `domain` may not use `ports`"));
    assert!(found[1].starts_with("2: `domain` does I/O"));
}

#[test]
fn application_and_ports_keep_their_distance() {
    let application = rules(
        "services/u/src/runs/application/mod.rs",
        "use super::adapters::postgres::Pg;\n",
    );
    assert_eq!(application, ["1: `application` may not use `adapters`"]);
    let ports = rules(
        "services/u/src/runs/ports/mod.rs",
        "use super::{application::Accepted, domain::Work};\n",
    );
    assert_eq!(ports, ["1: `ports` may not use `application`"]);
}

#[test]
fn another_modules_layers_are_out_of_reach() {
    let found = rules(
        "services/u/src/runs/adapters/modules.rs",
        "use crate::governance::domain::Grant;\nuse crate::governance::decide;\n",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("another module is reached only through its `mod.rs`"));
}

#[test]
fn comments_and_aliases_are_read_correctly() {
    let code = "// use super::adapters::x;\nuse super::{domain::Database as Base};\n";
    assert_eq!(
        rules("services/u/src/runs/ports/mod.rs", code),
        Vec::<String>::new()
    );
}
