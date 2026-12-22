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
service, Dex as the test OIDC provider, the end-to-end test's notes API and the test model provider,
isolated per worktree), print its host ports, and remove it:

```sh
moon run local:up
moon run local:ports
moon run local:down
```

`moon run local:up` prints, as `label: value` lines, the platform's address, Dex's issuer, the
platform's client id and secret at Dex, and Dex's two test users with their passwords:
`admin@xor.example`, who redeems a project's invitation and so becomes its project admin, and
`visitor@xor.example`, who is never a project admin, so `console` refuses to sign them in, and the
notes API key to enter in `console`, which the notes API accepts and `vault`'s configuration never
holds; a model provider's key to enter in `console`, which the test model provider accepts, as it
accepts any; and how to start the notes example's chat. The first time, it also prints the operator
credential. These values are made once per Compose project, one per worktree, and
kept in `target/local/<Compose project>/`, never committed; the platform's and Dex's host ports are
kept there too, since Dex's configuration names them, and every other host port is left to Docker.
`moon run local:down` removes them with the stack, so the next start makes new ones. To sign in, with
the printed values:

```sh
xor login --operator <platform>
xor projects create <name> --oidc <issuer> --client-id xor-console
```

`xor login` asks for the operator credential and `xor projects create` for the client secret. Open
the invitation link `xor projects create` prints, and sign in at Dex as `admin@xor.example`; after
that, the project's console address, `<platform>/console/<project id>/`, signs the project admin in
again. `moon run local:up` builds `console` first, into `web/console/dist`, and `conductor` serves
that build.

`sandbox` does not keep the component a deploy builds as the project's tools, so they run only once
its component is placed, as `moon run local:up` places the end-to-end project's. After `xor deploy`,
place it with the project's id and folder, from the repository's root:

```sh
moon run local:tool -- <project id> examples/notes/xor
```

Every model call of the local run reaches the test model provider, `egress` sending both kinds,
`anthropic` and `openai`, to it over plain HTTP on the Compose network; with nothing scripted, it
answers from the last message, so `add a note <text>` asks for `add_note` and `list my notes` for
`list_notes`. `moon run local:ports` prints its control port as `model`, where a test scripts its
answers ([`tools/model`](tools/model/README.md)). To talk to a real provider instead, start the run
with the override set to nothing, so `egress` reaches each kind's official address over TLS, and
enter the provider's real key in `console`:

```sh
XOR_EGRESS_MODEL_PROVIDERS= moon run local:up
```

Talking to the notes example's agent from a terminal is in
[examples/notes](examples/notes/README.md).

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
| Run the end-to-end tests of the governed write, of deploys, the examples included, and of a project admin governing a project in `console` while an app talks to its agent, in Docker and Chromium | `moon run repo:e2e` |
| Install the Chromium `console`'s end-to-end test drives | `moon run repo:browsers` |
| Run the TypeScript SDK's tests | `moon run repo:sdk-test` |
| Run `console`'s tests, and build it | `moon run repo:console-test repo:console-build` |
| Run the pull-request workflow in containers, as GitHub would for a pull request to `main` | `act pull_request` |

proto ignores the plugins of `.prototools` in a folder it does not trust, so the first `proto
install` installs only proto's built-in tools; `moon run repo:setup` trusts the repository with
`proto trust` and installs the rest.

## Units

| Unit | Folder | What it does |
|---|---|---|
| [conductor](services/conductor/README.md) | `services/conductor` | Runs each agent's sessions and turns, asking its model through `egress` and its tools through Grants and approvals; governs tool calls, hands out runs and records every call, model calls included, before it leaves, and meters their tokens; makes projects and passes each OIDC client secret to `vault` sealed; signs project admins in to `console` through `egress`, serves `console`'s files, and lets a project admin approve a version's changes, enter each connector's credential and each declared model provider's key, sealed, and revoke a Grant, a credential or a key |
| [contracts](contracts/README.md) | `contracts` | The schemas of what crosses between units |
| [vault](services/vault/README.md) | `services/vault` | Keeps each project's credentials sealed for its own key, and gives `egress` the one a call, a code exchange or a model call needs |
| [egress](services/egress/README.md) | `services/egress` | Sends a run's call to its external system and an agent's model call to its provider, each once `conductor` recorded it, and reaches a project's OIDC providers for `conductor`, each only at its configured base URL |
| [sandbox](services/sandbox/README.md) | `services/sandbox` | Runs tools as WebAssembly components, a project's runs at once, each in its own instance and its only way out its calls, and keeps each project's compiled component |
| [link](crates/link/README.md) | `crates/link` | Shared library: HTTP to one configured base URL, and nowhere else |
| [protocol](crates/protocol/README.md) | `crates/protocol` | Shared library: the internal contracts' wire types |
| [config](crates/config/README.md) | `crates/config` | Shared library: a unit's settings from the environment, checked at start |
| [cli](cli/README.md) | `cli` | `xor`: starts a project from a template, signs in, creates projects with their OIDC providers' client secrets sealed for `vault`, deploys them, and lists a project's agent sessions and each one's trace, without content |
| [sdk-typescript](sdk/typescript/README.md) | `sdk/typescript` | `@aikuora/xor`: a project's connectors, tools, model providers, models and agents in TypeScript, and the build that bundles them; `@aikuora/xor/client`, the session client an app talks to a project's agents with |
| [examples](examples/README.md) | `examples` | Project codebases a builder copies to start a project, each showing one feature of Xor |
| [console](web/console/README.md) | `web/console` | The web app where a project admin governs one project: approves what each version asks, enters each system's key and each declared model provider's key, sealed in the browser, and revokes an action or a key |

`tools/checks` holds the repository's own checks, `tools/schema` holds the contract tests'
shared checks, with jsonschema, and [`tools/model`](tools/model/README.md) is the test model
provider the tests script and the local run answers every model call with, never deployed
elsewhere.

## Documentation

| Document | What it answers |
|---|---|
| [docs/checks.md](docs/checks.md) | What does each check reject, when does the CI run it, and how do the hooks run them? |
| [docs/releases.md](docs/releases.md) | How is the TypeScript SDK released? |
| [CONTRIBUTING.md](CONTRIBUTING.md) | How do I propose a change? |
