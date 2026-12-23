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
service, Dex as the test OIDC provider, the test issuer as the team issuer, the end-to-end test's
notes API, the test model provider and, with the `app` profile, the notes example's web app,
isolated per worktree), print
its host ports, and remove it:

```sh
moon run local:up
moon run local:ports
moon run local:down
```

`moon run local:up` prints, as `label: value` lines, the platform's address, Dex's issuer, the
platform's client id and secret at Dex, the test app's client id and secret at Dex, whose password
grant gives a test an end user's ID token without a browser, and Dex's two test users with their
passwords:
`admin@xor.example`, who redeems a project's invitation and so becomes its project admin, and
`visitor@xor.example`, who is never a project admin, so the engine refuses to sign them in, and the
notes API key a project admin enters through a governance client, which the notes API accepts and
`vault`'s configuration never holds; a model provider's key to enter so too, which the test model
provider accepts, as it accepts any; the notes web app's address and its client id at Dex, to add
so too; and
the team issuer's address, its control port's and the engine's client id there, `xor`. The first time, it also prints the operator credential. These values are made once per Compose project, one per worktree, and
kept in `target/local/<Compose project>/`, never committed; the platform's, Dex's, the notes web
app's and the test issuer's host ports are kept there too, since Dex's configuration and the team
issuer's setting name them, and every other host port is left to Docker. So are the installation's
authority, each server's certificate and key, made for its name alone, `conductor`'s request keys
and the engine's own key, which `tools/keys` makes in `keys/` there; the units
reach each other, PostgreSQL and OpenBao only over TLS 1.3, each trusting only that authority, and
each is only on the Compose networks of the peers it reaches, which are internal, and only `egress`
is on the network of the test external systems. Docker publishes no port from an internal network,
so the platform listener's and PostgreSQL's ports each have a network of their own, which the notes
app alone shares with conductor. Those two are not internal, so they also give conductor and
PostgreSQL a route out that neither uses, and the notes app there reaches conductor's internal
listener, which still asks for a key. PostgreSQL takes a network connection only over TLS, so a client
on this machine reaches its published port with `sslmode=require` at least; `docker exec` with
`psql` reaches it through its local socket. The images' cargo target
cache is named after the worktree, so a worktree's build never reuses what another compiled. The notes web app starts once
`sh deploy/local/run.sh app-secret <project id>` gives it the secret the project admin was shown
when its client id was added, and builds its pages first, as `moon run local:up` does again only
once the app has a project ([how](examples/notes/README.md#on-this-repositorys-local-run)).
`moon run local:down` removes them with the stack, so the next start makes new ones. To sign in, with
the printed values:

```sh
xor login --operator <platform>
xor projects create <name> --oidc <issuer> --client-id xor-console
```

Follow the engine's event feed, every project's action record as it commits, with the operator
credential `moon run local:up` printed the first time; `curl` resumes after an event with
`-H "Last-Event-ID: <position>"`:

```sh
curl -N -H "Authorization: Bearer <operator credential>" <platform>/v1/events/stream
```

`xor login` asks for the operator credential and `xor projects create` for the client secret. The
invitation `xor projects create` prints is a token: a governance client the installer registered
(`XOR_CONDUCTOR_GOVERNANCE_CLIENTS`) passes it to the governance API's `authorize`, and the project
admin signs in at Dex as `admin@xor.example`, which redeems it; after that, the client signs them
in again without it. The engine is headless: it serves no page, and a project admin governs only
through the governance API. The local run registers a governance client only when it is started
with one, as in
`XOR_CONDUCTOR_GOVERNANCE_CLIENTS='[{"id":"cli","redirect_uris":["http://127.0.0.1/callback"]}]' moon run local:up`,
whose loopback address matches any port.

A deploy's build keeps the component it compiled with its version, in `conductor`'s PostgreSQL,
and each run loads the component of the version that was newest when its tool call was asked for,
so a project's tools run once `xor deploy` says its version runs.

Every model call of the local run reaches the test model provider, `egress` sending both kinds,
`anthropic` and `openai`, to it over plain HTTP on the Compose network; with nothing scripted, it
answers from the last message, so `add a note <text>` asks for `add_note` and `list my notes` for
`list_notes`. `moon run local:ports` prints its control port as `model`, where a test scripts its
answers ([`tools/model`](tools/model/README.md)). To talk to a real provider instead, start the run
with the override set to nothing, so `egress` reaches each kind's official address over TLS, and
enter the provider's real key through a governance client:

```sh
XOR_EGRESS_MODEL_PROVIDERS= moon run local:up
```

The local run's engine has a team issuer, the test issuer
([`tools/issuer`](tools/issuer/README.md)), so a project made with `team: true` is governed by the
builder's team: it gets no invitation, and its admins sign in there, with no password, as the
person a sign-in's `login_hint` names, once a test has set them, with the projects they govern, on
the control port `moon run local:ports` prints as `team-issuer-control`.

Format the Rust and TypeScript code:

```sh
moon run repo:format
```

| Other task | Command |
|---|---|
| Run the checks a change affects, as the CI does | `moon ci` |
| Run the unit tests, the contract tests and the checks' fixture tests | `moon run repo:test` |
| Check that the local run's cleanup removes only the images this repository built | `moon run local:test` |
| Write every generated contract from its unit's code | `moon run repo:contracts` |
| Check the migrations' catalog, in containers | `moon run repo:catalog` |
| Run the units' tests against their migrations in PostgreSQL, and against OpenBao, in containers | `moon run repo:integration` |
| Run the end-to-end tests of deploys, with the CLI, the examples included, and of the engine's flows through its APIs with its fixtures, governed, used and followed, in Docker, with no browser | `moon run repo:e2e` |
| Run the TypeScript SDK's tests | `moon run repo:sdk-test` |
| Run `console`'s tests, and build it | `moon run repo:console-test repo:console-build` |
| Run the pull-request workflow in containers, as GitHub would for a pull request to `main` | `act pull_request` |

proto ignores the plugins of `.prototools` in a folder it does not trust, so the first `proto
install` installs only proto's built-in tools; `moon run repo:setup` trusts the repository with
`proto trust` and installs the rest.

## Units

| Unit | Folder | What it does |
|---|---|---|
| [conductor](services/conductor/README.md) | `services/conductor` | Runs each agent's sessions and turns, asking its model through `egress` and its tools through Grants and approvals; governs tool calls, each call of a run a step that a write's approval by the person the run acts for lets out, shown in an interface tree whose action node and version they answer with, or ends rejected or expired, hands out runs, replayed from their start once approved, and records every call, model calls included, before it leaves, with its answer, and meters model tokens, executions and each run attempt's compute for the person who asked, answering a project's usage to its operator; makes projects and passes each OIDC client secret to `vault` sealed; trades an app's end user's ID token for a platform token every end user's call carries, and signs them out; serves no page: signs project admins in through `egress` for a governance client's governance token, and lets a project admin approve a version's changes, enter each connector's credential and each declared model provider's key, sealed, add or remove an app, and revoke a Grant, a credential or a key |
| [contracts](contracts/README.md) | `contracts` | The schemas of what crosses between units |
| [vault](services/vault/README.md) | `services/vault` | Keeps each project's credentials sealed for its own key, and gives `egress` the one a call, a code exchange or a model call needs |
| [egress](services/egress/README.md) | `services/egress` | Sends a run's call to its external system, built only from the call as `conductor` recorded it, and an agent's model call to its provider, each once `conductor` recorded it, and has `conductor` keep each one's outcome, and reaches a project's OIDC providers for `conductor`, each only at its configured base URL |
| [sandbox](services/sandbox/README.md) | `services/sandbox` | Runs tools as WebAssembly components, each run from the one its version's build kept, a project's runs at once, each in its own instance and its only way out its calls, an attempt ending where a call waits for its approval; builds each version's component and keeps it compiled |
| [link](crates/link/README.md) | `crates/link` | Shared library: HTTP to one configured base URL, and nowhere else, to another unit over TLS 1.3 trusting only the installation's authority; and the TLS 1.3 listener the server units serve with |
| [protocol](crates/protocol/README.md) | `crates/protocol` | Shared library: the internal contracts' wire types |
| [config](crates/config/README.md) | `crates/config` | Shared library: a unit's settings from the environment, checked at start |
| [cli](cli/README.md) | `cli` | `xor`: starts a project from a template, signs in, creates projects with their OIDC providers' client secrets sealed for `vault`, deploys them, and lists a project's agent sessions and each one's trace, without content |
| [sdk-typescript](sdk/typescript/README.md) | `sdk/typescript` | `@aikuora/xor`: a project's connectors, tools, model providers, models and agents in TypeScript, and the build that bundles them; `@aikuora/xor/client`, which trades an app's end user's ID token for a platform token and talks to a project's agents as that person |
| [examples](examples/README.md) | `examples` | Project codebases a builder copies to start a project, each showing one feature of Xor |
| [console](web/console/README.md) | `web/console` | The web app where a project admin governed one project through the cookie session the engine no longer has, kept building and tested against the frozen platform API it was written for; the engine serves it no more |

`tools/checks` holds the repository's own checks, `tools/schema` holds the contract tests'
shared checks, with jsonschema, [`tools/model`](tools/model/README.md) is the test model
provider the tests script and the local run answers every model call with, never deployed
elsewhere, and [`tools/keys`](tools/keys/README.md) makes an installation's authority, a
certificate for each server's name and `conductor`'s request keys, once per local run.

## Documentation

| Document | What it answers |
|---|---|
| [docs/checks.md](docs/checks.md) | What does each check reject, when does the CI run it, and how do the hooks run them? |
| [docs/releases.md](docs/releases.md) | How is the TypeScript SDK released? |
| [CONTRIBUTING.md](CONTRIBUTING.md) | How do I propose a change? |
