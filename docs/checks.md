# What does each check reject?

`moon run repo:check` runs every check below; `moon ci` runs those a change affects. Each fails on
what its row says.

| Check | What fails it |
|---|---|
| `format-check` | Rust code rustfmt would change |
| `ts-format-check` | TypeScript code, `.ts` and `.tsx`, Oxfmt would change |
| `ts-lint` | any Oxlint warning: a file over 400 lines, a function over 60 lines, nesting over 4, more than 5 parameters, a complexity over 10, `any`, or a React component that sets markup from a string |
| `typecheck` | a TypeScript type error, with the tool's import types generated from `contracts/external/tool.wit` and `console`'s platform API client generated from the frozen copy `web/console/contract/platform.openapi.json` |
| `console-test` | a failing test of `console`'s, with Vitest |
| `console-build` | `console` failing to build |
| `clippy` | any Clippy lint of `Cargo.toml` and `clippy.toml`: unsafe code, `unwrap`, a function over 60 lines, nesting over 4, more than 5 parameters, a lint silenced without a reason, a tracing macro outside the `telemetry` crate, a direct TCP connection, printing to the terminal |
| `deny` | a dependency with a license outside the list, from an unknown source, with an advisory, or a banned crate used outside its wrappers |
| `filesize` | a code file over 400 lines without its tests |
| `reasons` | a suppression of a check without its reason, or a lint silenced where it may not be: a tracing macro outside `telemetry`, a direct TCP connection outside `egress`, `link` and `vault-key-provider`, printing outside `cli` and `checks`, and unsafe code anywhere but `services/sandbox/src/runs/adapters/kept.rs` |
| `lint-config` | lint configuration below the root, or a crate that does not inherit the workspace's lints |
| `complexity` | a function with a cyclomatic complexity over 10 (lizard) |
| `duplication` | a duplicated block over 50 tokens (jscpd) |
| `catalog` | a table of a unit's migrations without project or organization isolation, but the restricted tables (`operator_credential`, `seal`, `feed_floor`), readable by one role only, and the event feed's `event`, which must isolate its rows by `operator_id`; a record that can be changed (in a unit whose catalog names its record); or a function with its owner's rights other than the erasure function, the work functions, each returning only project ids, read by a role that sees only the columns its functions name, and the event feed's expiry, each called only by the application role |
| `layers` | in a module of a unit or of `cli`, `domain` using another layer or doing I/O, `application` using `adapters`, `ports` using `application` or `adapters`, or a module using another module's layers instead of its `mod.rs` |
| `published` | an example in `examples/` without a version of its own, or whose range of `@aikuora/xor` neither a published version, as the registry answers, nor the SDK's next release, worked out from git's history and tags as release-please will, satisfies. A range may so ask for a version not published yet, and a fresh copy cannot install until a maintainer merges the release pull request and that version is published ([how](releases.md#examples-written-for-the-next-release)). It cannot run on a shallow clone or one without the SDK's tags |
| `osv` | a known vulnerability in a lockfile |
| `secrets` | a secret anywhere in the history (betterleaks, by `betterleaks.toml`'s rules: its own, except an example signed request whose signature is all zero bytes) |
| `links`, `diagrams` | a broken link between files, or a Mermaid diagram that does not compile |
| `workflows` | a workflow file actionlint rejects |

`target/tools/bin/checks <check> <root>`, the binary of `tools/checks` that the tasks build, runs
the checks of the repository's own code on any repository root: it prints one `path:line: rule:
message` line per violation and exits 0 when there is none, 1 when there are violations and 2 when
the check cannot run.

## When it runs

GitHub Actions runs the same moon tasks, at four moments:

| When | Workflow | What runs | What it holds back |
|---|---|---|---|
| Every push to a pull request | `pull-request.yml` | `moon ci` over what the change affects: every check above but `catalog`, plus `test` and `sdk-test`; `catalog` and the units' tests in PostgreSQL or OpenBao, in containers, only when the change affects them. Each job runs only the tasks it names and what they need, never a task that depends on them (`--downstream none`), so no end-to-end test runs | The pull request: its four jobs must pass before it enters `main` |
| Every pull request, when opened, pushed to or its title edited | `pull-request-title.yml` | `committed` over the subject the squash will write on `main`: the title followed by ` (#N)` | The pull request, like the four jobs above |
| Every push to `main` | `main.yml` | Saves the build cache, installs Playwright's Chromium with the runner's libraries, runs the end-to-end tests (`e2e`), and lets release-please update its release pull request and, once that pull request merges, tag each component and draft its Release | Nothing: the change is already on `main`, and a failure shows on its commit |
| Every night, only if `main` changed since the last successful night, or by hand | `nightly.yml` | Regardless of what changed: `catalog`, the PostgreSQL and OpenBao tests, `e2e` with Playwright's Chromium, `osv`, `secrets` and `workflows`. It also names `check`, `links-external` and `coverage`, which moon skips there, since those tasks are marked `runInCI: false` and GitHub Actions sets `CI` | Nothing: a failure shows on the run |
| A release, started by each release tag release-please pushes | `release.yml` | `repo:check` and `repo:e2e`, with `CI` unset so moon runs `check`: every check and test, the end-to-end tests included, with Playwright's Chromium | The publication: the only place where the end-to-end tests block anything; a rehearsal publishes nothing |

The pre-commit hook formats the staged Rust and TypeScript files, runs the checks the staged files affect and scans
them for secrets; the commit-msg hook validates the message with `committed.toml`.

## The end-to-end tests

`moon run repo:e2e` runs three tests, one after the other, each on the local stack in Docker under
a Compose project of its own, removed when it ends: deploys of the deploy test's own project
(`cli/tests/deployed`) and of every example (`cli/tests/e2e_deploy.rs`); the engine's own deploys
of its fixtures through the operation and deploy APIs (`services/conductor/tests/e2e`, below); and
a project admin governing a deployed project in `console` while an app talks to its agent through the platform API's sessions, at the test model provider,
and an end user approves and rejects its writes in the notes web app
(`web/console/tests/e2e/governs.test.ts`, Playwright in Chromium, described in
[`console`'s README](../web/console/README.md#end-to-end-test)). It first builds `console`, the
notes web app, the CLI and the SDK, and installs Playwright's Chromium (`repo:browsers`), which
needs nothing more on a Mac; on Linux, the workflows install it with `--with-deps`, for the
libraries it needs. `console`'s test fails on any content-security-policy violation in console or
in the notes web app, and on either key it entered, the notes API's or the model provider's,
either app's secret, the key platform tokens are signed with or their header, found in any log,
container configuration, database row, session event, record content, run input, step, answer or
prompt the model received.

`services/conductor/tests/e2e` is the pnpm package `e2e`, run by Vitest through Vite+ with no
SDK, example, CLI or browser. Its clients of the platform, governance, operation, deploy and events
APIs are generated with orval, and the project format's types with json-schema-to-typescript, from
the contracts (`repo:e2e-generate`, never committed). It also holds the helpers that need no
browser, which `console`'s test imports from it: the stack, the walls and their probe, the search
for secrets, the agent's sessions, the test model, the test app's token exchange, the usage, the
notes' turns and the measurements. A fixture, in `fixtures/`, is a manifest of the project
format and the plain JavaScript of one object with a function per tool; the harness (`bundle.ts`)
writes it as the one ES module the deploy API takes, which imports only the connector's `call`.
`deploys.test.ts` starts the stack under `xor-e2e-<pid>`: the operator creates a project trusting
the stack's Dex, sealing Dex's client secret for `vault` itself with HPKE, as `xor projects create`
does; it gets a deploy credential and uploads the notes fixture, whose version runs with its changes
waiting and keeps exactly the fixture's manifest, compared in SQL as JSON; and once those changes
are approved, which the test writes as the Grants an approval writes, an unchanged second deploy has
nothing waiting. Alone, against a stack it starts itself, it runs with
`pnpm --filter e2e run e2e` after `moon run repo:e2e-generate`.
