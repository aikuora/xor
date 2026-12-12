# Xor

The open core of Xor, under the [Apache-2.0 license](LICENSE), for the people and agents who build
it: its units, and the devtools, checks, git hooks and workflows that judge every change.

## How to run it

Install proto, the C toolchain with git (on a Mac, `xcode-select --install`), and Docker: the docker
CLI with a running engine and the Compose plugin, from any provider (Docker Desktop, OrbStack,
Colima). The repository installs everything else, Rust included, and its tasks use the current
Docker context. Every command runs from the repository's root and works as written in a clean clone.

Install every pinned tool, the Node devtools and the git hooks:

```sh
proto install && moon run repo:setup
```

Run every check, changed or not:

```sh
moon run repo:check
```

Format the Rust code:

```sh
moon run repo:format
```

| Other task | Command |
|---|---|
| Run the checks a change affects, as the CI does | `moon ci` |
| Run the unit tests and the checks' fixture tests | `moon run repo:test` |
| Check the migrations' catalog, in containers | `moon run repo:catalog` |
| Run the units' tests against their migrations in PostgreSQL, in containers | `moon run repo:integration` |
| Run the pull-request workflow in containers, as GitHub would for a pull request to `main` | `act pull_request` |

proto ignores the plugins of `.prototools` in a folder it does not trust, so the first `proto
install` installs only proto's built-in tools; `moon run repo:setup` trusts the repository with
`proto trust` and installs the rest.

### The checks

| Check | What fails it |
|---|---|
| `format-check` | Rust code rustfmt would change |
| `clippy` | any Clippy lint of `Cargo.toml` and `clippy.toml`: unsafe code, `unwrap`, a function over 60 lines, nesting over 4, more than 5 parameters, a lint silenced without a reason, a tracing macro outside the `telemetry` crate, a direct TCP connection, printing to the terminal |
| `deny` | a dependency with a license outside the list, from an unknown source, with an advisory, or a banned crate used outside its wrappers |
| `filesize` | a code file over 400 lines without its tests |
| `reasons` | a suppression of a check without its reason |
| `lint-config` | lint configuration below the root, or a crate that does not inherit the workspace's lints |
| `complexity` | a function with a cyclomatic complexity over 10 (lizard) |
| `duplication` | a duplicated block over 50 tokens (jscpd) |
| `catalog` | a table of a unit's migrations without project or organization isolation, or a record that can be changed |
| `layers` | in a unit's module, `domain` using another layer or doing I/O, `application` using `adapters`, `ports` using `application` or `adapters`, or a module using another module's layers instead of its `mod.rs` |
| `osv` | a known vulnerability in a lockfile |
| `secrets` | a secret anywhere in the history (betterleaks) |
| `links`, `diagrams` | a broken link between files, or a Mermaid diagram that does not compile |
| `workflows` | a workflow file actionlint rejects |

`target/tools/bin/checks <check> <root>`, the binary of `tools/checks` that the tasks build, runs
the checks of the repository's own code on any repository root: it prints one `path:line: rule:
message` line per violation and exits 0 when there is none, 1 when there are violations and 2 when
the check cannot run.

The pre-commit hook formats the staged Rust files, runs the checks the staged files affect and scans
them for secrets; the commit-msg hook validates the message with `committed.toml`.

## Units

| Unit | Folder | What it does |
|---|---|---|
| [conductor](services/conductor/README.md) | `services/conductor` | Governs tool calls, hands out runs and records every call before it leaves |
| [contracts](contracts/README.md) | `contracts` | The schemas of what crosses between units |
| [vault](services/vault/README.md) | `services/vault` | Gives `egress` the one credential a request's connector needs |

`tools/checks` holds the repository's own checks, and `tools/schema` validates JSON against the
contracts' schemas in tests.

## Documentation

None yet: the repository has no `docs/`. How to propose a change:
[CONTRIBUTING.md](CONTRIBUTING.md).
