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

Start the governed chain on this machine (the four units, PostgreSQL, OpenBao as `vault`'s key
service and the end-to-end test's notes API, isolated per worktree), print its host ports, and
remove it:

```sh
moon run local:up
moon run local:ports
moon run local:down
```

Format the Rust and TypeScript code:

```sh
moon run repo:format
```

| Other task | Command |
|---|---|
| Run the checks a change affects, as the CI does | `moon ci` |
| Run the unit tests, the contract tests and the checks' fixture tests | `moon run repo:test` |
| Write every generated contract from its unit's code | `moon run repo:contracts` |
| Check the migrations' catalog, in containers | `moon run repo:catalog` |
| Run the units' tests against their migrations in PostgreSQL, and against OpenBao, in containers | `moon run repo:integration` |
| Run the end-to-end tests of the governed write and of deploys, the examples included, in Docker | `moon run repo:e2e` |
| Run the TypeScript SDK's tests | `moon run repo:sdk-test` |
| Run the pull-request workflow in containers, as GitHub would for a pull request to `main` | `act pull_request` |

proto ignores the plugins of `.prototools` in a folder it does not trust, so the first `proto
install` installs only proto's built-in tools; `moon run repo:setup` trusts the repository with
`proto trust` and installs the rest.

## Units

| Unit | Folder | What it does |
|---|---|---|
| [conductor](services/conductor/README.md) | `services/conductor` | Governs tool calls, hands out runs and records every call before it leaves; makes projects and passes each OIDC client secret to `vault` sealed; signs project admins in to `console` through `egress`, serves `console`'s files, and lets a project admin approve a version's changes, enter each connector's credential, sealed, and revoke a Grant or a credential |
| [contracts](contracts/README.md) | `contracts` | The schemas of what crosses between units |
| [vault](services/vault/README.md) | `services/vault` | Keeps each project's credentials sealed for its own key, and gives `egress` the one a call or a code exchange needs |
| [egress](services/egress/README.md) | `services/egress` | Sends a run's call to its external system once `conductor` recorded it, and reaches a project's OIDC providers for `conductor`, each only at its configured base URL |
| [sandbox](services/sandbox/README.md) | `services/sandbox` | Runs tools as WebAssembly components, whose only way out is their run's call |
| [link](crates/link/README.md) | `crates/link` | Shared library: HTTP to one configured base URL, and nowhere else |
| [protocol](crates/protocol/README.md) | `crates/protocol` | Shared library: the internal contracts' wire types |
| [config](crates/config/README.md) | `crates/config` | Shared library: a unit's settings from the environment, checked at start |
| [cli](cli/README.md) | `cli` | `xor`: starts a project from a template, signs in, creates projects with their OIDC providers' client secrets sealed for `vault`, and deploys them |
| [sdk-typescript](sdk/typescript/README.md) | `sdk/typescript` | `@aikuora/xor`: a project's connectors and tools in TypeScript, and the build that bundles them |
| [examples](examples/README.md) | `examples` | Project codebases a builder copies to start a project, each showing one feature of Xor |

`tools/checks` holds the repository's own checks, and `tools/schema` holds the contract tests'
shared checks, with jsonschema.

## Documentation

| Document | What it answers |
|---|---|
| [docs/checks.md](docs/checks.md) | What does each check reject, when does the CI run it, and how do the hooks run them? |
| [docs/releases.md](docs/releases.md) | How is the TypeScript SDK released? |
| [CONTRIBUTING.md](CONTRIBUTING.md) | How do I propose a change? |
