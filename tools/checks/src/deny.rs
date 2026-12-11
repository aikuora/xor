//! Dependencies have allowed licenses, come from known sources, and banned crates are used only
//! by their wrappers, as `deny.toml` says. Advisories are left to the repository's own task,
//! which needs the network.

use std::path::Path;

use serde_json::Value;

use crate::{error::CheckError, report, tools, violation::Violation};

pub const RULE: &str = "deny";

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    let cargo_deny = tools::pinned("cargo-deny")?;
    let args = [
        "deny",
        "--offline",
        "--format",
        "json",
        "check",
        "bans",
        "licenses",
        "sources",
    ];
    let output = tools::run(&cargo_deny, args, root)?;
    let violations = parse(&String::from_utf8_lossy(&output.stderr));
    report::judged("cargo-deny", &output, violations)
}

/// cargo-deny writes one JSON diagnostic per line; the rule is its code, such as `banned` or
/// `rejected`, and the message starts with the crate it is about.
pub fn parse(diagnostics: &str) -> Vec<Violation> {
    diagnostics
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|value| value["type"] == "diagnostic" && value["fields"]["severity"] == "error")
        .map(|value| {
            let fields = &value["fields"];
            let code = fields["code"].as_str().unwrap_or(RULE);
            let message = fields["message"].as_str().unwrap_or_default();
            let krate = &fields["graphs"][0]["Krate"];
            let message = match (krate["name"].as_str(), krate["version"].as_str()) {
                (Some(name), Some(version)) => format!("{name} {version}: {message}"),
                _ => message.to_owned(),
            };
            Violation::new("Cargo.lock", 0, code, message)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn no_diagnostic_means_no_violation() {
        assert_eq!(parse(""), [] as [crate::violation::Violation; 0]);
    }

    #[test]
    fn an_error_becomes_a_violation_named_by_its_code() {
        let line = r#"{"type":"diagnostic","fields":{"severity":"error","code":"banned","message":"crate 'reqwest = 0.13.0' is explicitly banned"}}"#;
        let violations = parse(line);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, "banned");
    }

    #[test]
    fn a_warning_is_not_a_violation() {
        let line = r#"{"type":"diagnostic","fields":{"severity":"warning","code":"license-not-encountered","message":"unused"}}"#;
        assert_eq!(parse(line), [] as [crate::violation::Violation; 0]);
    }
}
