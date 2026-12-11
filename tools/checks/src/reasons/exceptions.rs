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

/// The guarded lints a lint attribute at `line` of `path`, in the crate at `crate_folder`,
/// silences outside their crates. A crate is known by the name of its own folder, the one that
/// holds its `Cargo.toml`, so a module named like an allowed crate inside another crate is not it.
pub fn judge(
    path: &str,
    crate_folder: Option<&str>,
    line: usize,
    attribute: &str,
) -> Vec<Violation> {
    let crate_name = crate_folder.map(|folder| folder.rsplit('/').next().unwrap_or(folder));
    GUARDED
        .iter()
        .filter(|(lint, crates)| {
            attribute.contains(lint) && !crate_name.is_some_and(|name| crates.contains(&name))
        })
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

#[cfg(test)]
mod tests {
    use super::judge;

    const TRACING: &str = concat!("#[", "expect(clippy::disallowed_macros, reason = \"r\")]");
    const PRINTING: &str = concat!("#[", "expect(clippy::print_stdout, reason = \"r\")]");

    #[test]
    fn an_attribute_without_a_guarded_lint_passes_anywhere() {
        assert_eq!(
            judge(
                "services/conductor/src/lib.rs",
                Some("services/conductor"),
                1,
                ""
            )
            .len(),
            0
        );
    }

    #[test]
    fn a_guarded_lint_silenced_in_its_crate_passes() {
        assert_eq!(
            judge(
                "crates/telemetry/src/lib.rs",
                Some("crates/telemetry"),
                1,
                TRACING
            )
            .len(),
            0
        );
        assert_eq!(
            judge(
                "tools/checks/src/main.rs",
                Some("tools/checks"),
                1,
                PRINTING
            )
            .len(),
            0
        );
    }

    #[test]
    fn a_guarded_lint_silenced_elsewhere_fails() {
        let violations = judge(
            "services/conductor/src/lib.rs",
            Some("services/conductor"),
            3,
            TRACING,
        );
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].line, 3);
    }

    #[test]
    fn a_module_named_like_an_allowed_crate_is_not_that_crate() {
        let path = "services/conductor/src/telemetry/mod.rs";
        assert_eq!(judge(path, Some("services/conductor"), 1, TRACING).len(), 1);
    }

    #[test]
    fn a_file_outside_any_crate_may_silence_no_guarded_lint() {
        assert_eq!(judge("build.rs", None, 1, PRINTING).len(), 1);
    }
}
