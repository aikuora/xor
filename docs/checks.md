# What does each check reject?

`moon run repo:check` runs every check below; `moon ci` runs those a change affects. Each fails on
what its row says.

| Check | What fails it |
|---|---|
| `format-check` | Rust code rustfmt would change |
| `ts-format-check` | TypeScript code Oxfmt would change |
| `ts-lint` | any Oxlint warning: a file over 400 lines, a function over 60 lines, nesting over 4, more than 5 parameters, a complexity over 10, or `any` |
| `typecheck` | a TypeScript type error, with the tool's import types generated from `contracts/external/tool.wit` |
| `clippy` | any Clippy lint of `Cargo.toml` and `clippy.toml`: unsafe code, `unwrap`, a function over 60 lines, nesting over 4, more than 5 parameters, a lint silenced without a reason, a tracing macro outside the `telemetry` crate, a direct TCP connection, printing to the terminal |
| `deny` | a dependency with a license outside the list, from an unknown source, with an advisory, or a banned crate used outside its wrappers |
| `filesize` | a code file over 400 lines without its tests |
| `reasons` | a suppression of a check without its reason |
| `lint-config` | lint configuration below the root, or a crate that does not inherit the workspace's lints |
| `complexity` | a function with a cyclomatic complexity over 10 (lizard) |
| `duplication` | a duplicated block over 50 tokens (jscpd) |
| `catalog` | a table of a unit's migrations without project or organization isolation, a record that can be changed, or a function with its owner's rights other than the erasure function and a work function that returns only project ids, read by a role that sees only the columns it names, and called only by the application role |
| `layers` | in a module of a unit or of `cli`, `domain` using another layer or doing I/O, `application` using `adapters`, `ports` using `application` or `adapters`, or a module using another module's layers instead of its `mod.rs` |
| `osv` | a known vulnerability in a lockfile |
| `secrets` | a secret anywhere in the history (betterleaks) |
| `links`, `diagrams` | a broken link between files, or a Mermaid diagram that does not compile |
| `workflows` | a workflow file actionlint rejects |

`target/tools/bin/checks <check> <root>`, the binary of `tools/checks` that the tasks build, runs
the checks of the repository's own code on any repository root: it prints one `path:line: rule:
message` line per violation and exits 0 when there is none, 1 when there are violations and 2 when
the check cannot run.

The pre-commit hook formats the staged Rust and TypeScript files, runs the checks the staged files affect and scans
them for secrets; the commit-msg hook validates the message with `committed.toml`.
