# cli

`xor`, the command line a builder starts a project from a template, signs in, creates projects,
deploys them and reads their agent sessions' traces with. It serves flow 2, deploying a project, and
the builder's debugging of an agent, through the platform listener's operation and deploy APIs
(`contracts/external/operation.openapi.json`, `contracts/external/deploy.openapi.json`), and
GitHub's archive of `main` of `aikuora/xor` for the templates.

| Command | What it does |
|---|---|
| `xor init [<folder>]` | Creates `xor/` in the current folder, or in the folder, which it makes if missing, from the default template, `starter`; refuses a folder that already has `xor/`; prints each file created and the next commands |
| `xor init --template` (`-T`) | Lists the templates, one line each with its name and the feature its `package.json` `description` names, to pick one with the arrow keys at a terminal; elsewhere it only prints the list and writes nothing |
| `xor init -T <name>` | Copies that template without asking |
| `xor login --operator <address>` | Keeps the operator credential, from standard input or a hidden prompt at a terminal, in the system's keychain for that platform, and makes that platform the one later commands use |
| `xor logout --operator <address>` | Removes that platform's operator credential from the system's keychain |
| `xor projects create <name> --oidc <issuer> --client-id <id>...` | Creates the project trusting each `--oidc` issuer with the `--client-id` that follows it (1 to 8 pairs), reads each provider's client secret, seals it so only the platform's `vault` opens it and stores it once, prints the project's id and its first project admin's invitation, and writes the id for that platform to `xor/.xor/project.json` |
| `xor deploy [<folder>]` | Builds `xor/`, or the folder, with pnpm and `@aikuora/xor/vite`, uploads the bundle as a new version and prints what waits for a project admin and which model providers need a key |
| `xor sessions [--limit <count>]` | Lists the project's newest agent sessions, newest first, 20 or `--limit` (1 to 100): each one's id, agent, state and when it was opened |
| `xor trace <session>` | Shows the session's trace: each turn's model steps and tool calls with their session step, kind, state, start, duration, provider name and kind, model, tokens by kind, finish reason, tool, run state and error code, never a prompt, an answer or a tool's input or output |

`--platform <address>` picks another platform than the one `xor login` chose, and `--project <id>`
of `xor deploy`, `xor sessions` and `xor trace` another project than `xor/.xor/project.json`'s, as
in CI. `cargo build -p cli` builds it as `target/debug/xor`.

## How it works

```mermaid
flowchart LR
  main["main: arguments, one command"]
  templates["templates: init"]
  archive["archive adapter: link, flate2 and tar"]
  choose["choose adapter: dialoguer"]
  folder["folder adapter: files"]
  session["session: login, logout, session"]
  projects["projects: create, project_id"]
  secrets["secrets adapter: stdin or dialoguer"]
  sealer["sealer adapter: hpke"]
  deploy["deploy: deploy, answer"]
  traces["traces: sessions, trace, listed, traced"]
  keychain["keychain adapter: keyring-core"]
  config["config adapter: a file"]
  prompt["prompt adapter: stdin or dialoguer"]
  api["API adapters: link"]
  pnpm["pnpm adapter"]
  main --> templates
  templates --> archive
  templates --> choose
  templates --> folder
  main --> session
  main --> projects
  main --> deploy
  main --> traces
  session --> keychain
  session --> config
  session --> prompt
  projects --> api
  projects --> secrets
  projects --> sealer
  deploy --> api
  deploy --> pnpm
  deploy -- "the project's id" --> projects
  traces --> api
  traces -- "the project's id" --> projects
```

**templates** copies an example of `examples/` on `main` of `aikuora/xor` into a new `xor/`. It
refuses a folder whose `xor/` exists before downloading anything, and creates `xor/` so that one
appearing meanwhile is still refused, removing it again if a file cannot be written. The archive
adapter gets `https://codeload.github.com/aikuora/xor/tar.gz/refs/heads/main` once per command,
refusing more than 32 MiB downloaded, 128 MiB unpacked or 5,000 entries, and reads it in memory:
each `examples/<name>/xor/` with a `package.json` is a template, of which only regular files whose
path holds plain names without control characters are kept, so nothing is ever written outside
`xor/` and no path printed can draw on the terminal. `-T` asks only when
standard input and standard error are a terminal, with dialoguer's list. Interface: `init`,
`Pick`, `Outcome`, `TemplateName`, `created`, `list`, and the adapters `GitHubArchive`,
`TerminalChoose` and `LocalFolder`.

**session** keeps only secrets in the system's keychain: one entry per platform, of the service
`xor:<host[:port]>` and the account `operator`, holding its operator credential, so each platform
shows under its own name. The current platform's address, no secret, is the file `platform` in
`xor`'s configuration folder: `$XDG_CONFIG_HOME/xor`, else `%APPDATA%\xor` on Windows, else
`~/.config/xor`. An address is `http` or `https`, a host and maybe a port, lowercase, so one
platform is always kept under one name. Interface: `login`, `logout`, `session`, `Session`,
`Address`, `Credential`, and the adapters `SystemKeychain` (keyring-core with the macOS Keychain,
Linux keyutils or the Windows Credential Manager), `ConfigFolder` and `TerminalPrompt`.

**projects** owns `xor/.xor/project.json`, `{"projects": {"<address>": "<id>"}}`: creating a
project adds its id for that platform and keeps the others'. Each `--oidc` takes the `--client-id`
that follows it, by their positions among the arguments; an issuer without its client id, or a
client id before any issuer, is refused before anything is asked. An issuer is an `https://` URL,
or an `http://localhost` one, which the platform accepts only where its operator allows local
issuers, such as the local stack; the platform decides. The invitation is the token the first project
admin redeems by signing in with it through a governance client, which passes it to the
platform's `authorize`; an answer that is no such token is refused. Each provider's client secret is
read before the project is made, so a missing or invalid one makes nothing: at a terminal, a
hidden prompt per provider; otherwise one line of standard input per provider, in the order of the
`--oidc` options, without the spaces around it, at most 1 KiB, without control characters. Once
the project is made, for each provider in turn it gets the project's key and a ticket from the
sealing route, seals the secret through the `Sealer` port for that key with the sealed format's
`info` (`protocol`'s `sealed_info` of the project, the purpose `oidc-client`, the issuer and the
ticket), drops it, and stores the sealed bytes through the client-secret route. The secret is
never printed, logged or kept: its type hides it from `Debug` and cannot be copied. When the
platform made the project but a secret was not stored, the error names each such provider and
why, and still shows the id and the invitation, which is shown only once; when the file cannot be
written, it shows them too. Interface: `create`, `project_id`, `pair`, `NewProject`, `Ports`, the
`Files` port and the adapters `OperationApi`, `LocalFiles`, `TerminalSecrets` and `HpkeSealer`
(the `hpke` crate with the suite `vault` opens: base mode, DHKEM(X25519, HKDF-SHA256),
HKDF-SHA256 and AES-128-GCM, no additional data, bytes in unpadded base64url).

**deploy** checks that the folder holds a `package.json`, finds the project's id, checks that pnpm
is installed and runs `pnpm install --config.engine-strict=true`, so pnpm refuses a Node outside
`engines.node`, then `pnpm exec vite build`, with the builder's own pnpm; pnpm's output
is shown as it runs, and a failure adds one line saying what failed. It reads
`.xor/build/project.js`, refuses one over 8 MiB, gets a deploy credential with the operator
credential, uploads the bundle, and reads the version every second, up to 600 times, until it runs
or was refused. The answer is one line per change that waits for a project admin, with host,
credential kind, endpoint, method, path, effect, facts and where each travels, or what a tool may
call; beside them one line per model provider the version declares whose key a project admin has
yet to enter through the governance API, `+ provider <name>, kind <kind> (needs a key)`; and a warning when the
project has 1 project admin. A refused version makes `xor` exit 1.
Interface: `deploy`, `answer`, `runs`, `Ports`, `Target`, and the adapters `Pnpm`, `PlatformApi`
and `Sleep`.

**traces** reads the operation API's session routes with the operator credential, for the project
`--project` names or `xor/.xor/project.json` names for the platform, as a deploy finds it.
`xor sessions` prints a header and one line per session with aligned columns, or that the project
has no session yet. `xor trace` refuses a session id that is not a UUID before asking, then prints
the session, and under each turn one line per step: its session step, kind, state, start and
duration (`not ended` without one), then only what the step has: the provider with its kind, the
model, the tokens by kind (input, output, cache read, cache write and reasoning first, `no tokens`
when the provider reported none), the finish reason, the tool, its run's state and the error code.
The operation API answers no content, so none can be printed. A refusal is the platform's own
words, as for every command. Interface: `sessions`, `trace`, `listed`, `traced`, `Ports`, `Target`,
`SessionId`, `MOST_SESSIONS` and the adapter `OperationApi`.

## Contracts

It reads the operation and deploy APIs and writes the
[sealed credential](../contracts/external/sealed.schema.json) format; it owns none.

## Tests

`cargo nextest run -p cli`: the use cases with in-memory keychains, choices, files, platforms,
templates, folders, secrets and sealers; the pairing of `--oidc` with `--client-id` through clap's
own parsing; the sealer adapter, whose sealed bytes open with the `hpke` crate and the suite
`vault`'s adapter opens with, only with the same `info`
(`a_sealed_secret_opens_as_the_credential_store_opens_it_and_only_with_its_info`), and are of the
published format; the archive adapter against a stand-in serving archives built in the test (unsafe
paths, links, limits, another answer); the folder adapter in a scratch folder; the configuration
folder in a scratch folder; the keychain entries' names; the answer's text and `project.json`; the
session list's and the trace's text, and `--limit`'s range; the wire types against the documents'
examples; the API adapters against a stand-in platform; and the pnpm adapter with a stand-in
program. `moon run repo:e2e` runs `tests/e2e_deploy.rs`: on the local stack, `xor login`, `xor
projects create` with a client secret made for the run on standard input, which `conductor` marks
stored, `vault` holds sealed and neither database holds in clear, and three deploys of the
end-to-end project (first, unchanged, host changed), `xor sessions` of that project, which has none,
and `xor trace` of a session it does not have, which the platform refuses, then one project and its
first deploy per example in `examples/`. It points `XDG_CONFIG_HOME` at a scratch folder, and its
`xor login` keeps a credential in the system's keychain under the stack's address, new each run,
which `xor logout` removes when the test ends, even when it fails: the binary that made the entry,
which the keychain never asks about.