//! The lints that keep telemetry, connections and printing inside their crates may be silenced
//! only inside those crates; anywhere else a reason is not enough.

use crate::violation::Violation;

pub const RULE: &str = "exception-outside-its-crate";

/// Each guarded lint, and the folder names of the crates allowed to silence it: the telemetry
/// crate filters what traces carry, egress and the named adapters open connections, and the
/// command lines print to their user.
const GUARDED: [(&str, &[&str]); 4] = [
    ("clippy::disallowed_macros", &["telemetry"]),
    (
        "clippy::disallowed_methods",
        &["egress", "internal-client", "vault-key-provider"],
    ),
    ("clippy::print_stdout", &["cli", "checks"]),
    ("clippy::print_stderr", &["cli", "checks"]),
];

/// The guarded lints a lint attribute at `line` of `path` silences outside their crates.
pub fn judge(path: &str, line: usize, attribute: &str) -> Vec<Violation> {
    GUARDED
        .iter()
        .filter(|(lint, crates)| attribute.contains(lint) && !in_crate(path, crates))
        .map(|(lint, crates)| {
            Violation::new(
                path,
                line,
                RULE,
                format!("`{lint}` may be silenced only in {}", crates.join(", ")),
            )
        })
        .collect()
}

fn in_crate(path: &str, crates: &[&str]) -> bool {
    path.split('/').any(|folder| crates.contains(&folder))
}

#[cfg(test)]
mod tests {
    use super::judge;

    const TRACING: &str = concat!("#[", "expect(clippy::disallowed_macros, reason = \"r\")]");
    const PRINTING: &str = concat!("#[", "expect(clippy::print_stdout, reason = \"r\")]");

    #[test]
    fn an_attribute_without_a_guarded_lint_passes_anywhere() {
        assert_eq!(judge("services/conductor/src/lib.rs", 1, "").len(), 0);
    }

    #[test]
    fn a_guarded_lint_silenced_in_its_crate_passes() {
        assert_eq!(judge("crates/telemetry/src/lib.rs", 1, TRACING).len(), 0);
        assert_eq!(judge("tools/checks/src/main.rs", 1, PRINTING).len(), 0);
    }

    #[test]
    fn a_guarded_lint_silenced_elsewhere_fails() {
        let violations = judge("services/conductor/src/lib.rs", 3, TRACING);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].line, 3);
    }
}
