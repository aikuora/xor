# cli

`xor`, the command line a builder signs in, creates projects and deploys them with. It serves
flow 2, deploying a project, through the platform listener's operation and deploy APIs
(`contracts/external/operation.openapi.json`, `contracts/external/deploy.openapi.json`).

| Command | What it does |
|---|---|
| `xor login --operator <address>` | Keeps the operator credential, from standard input or a hidden prompt at a terminal, in the system's keychain for that platform, which later commands use |
| `xor projects create <name> --oidc <issuer>...` | Creates the project, prints its id and its first tenant admin's invitation, and writes the id for that platform to `xor/.xor/project.json` |
| `xor deploy [<folder>]` | Builds `xor/`, or the folder, with pnpm and `@aikuora/xor/vite`, uploads the bundle as a new version and prints what waits for a tenant admin |

`--platform <address>` picks another platform than the one `xor login` chose, and `xor deploy
--project <id>` another project than `xor/.xor/project.json`'s, as in CI. `cargo build -p cli`
builds it as `target/debug/xor`.

## How it works

```mermaid
flowchart LR
  main["main: arguments, one command"]
  session["session: login, session"]
  projects["projects: create, project_id"]
  deploy["deploy: deploy, answer"]
  keychain["keychain adapter: keyring-core"]
  prompt["prompt adapter: stdin or dialoguer"]
  api["API adapters: link"]
  pnpm["pnpm adapter"]
  main --> session
  main --> projects
  main --> deploy
  session --> keychain
  session --> prompt
  projects --> api
  deploy --> api
  deploy --> pnpm
  deploy -- "the project's id" --> projects
```

**session** keeps one keychain entry of the service `xor` per platform address, holding its
operator credential, and one more naming the current platform. An address is `http` or `https`, a
host and maybe a port, lowercase, so one platform is always kept under one name. Interface:
`login`, `session`, `Session`, `Address`, `Credential`, and the adapters `SystemKeychain`
(keyring-core with the macOS Keychain, Linux keyutils or the Windows Credential Manager) and
`TerminalPrompt`.

**projects** owns `xor/.xor/project.json`, `{"projects": {"<address>": "<id>"}}`: creating a
project adds its id for that platform and keeps the others'. When the platform made the project but
the file cannot be written, the error still shows the id and the invitation, which is shown only
once. Interface: `create`, `project_id`, `NewProject`, the `Files` port and the adapters
`OperationApi` and `LocalFiles`.

**deploy** checks that the folder holds a `package.json`, finds the project's id, checks that pnpm
is installed and runs `pnpm install --config.engine-strict=true`, so pnpm refuses a Node outside
`engines.node` and fetches the pnpm of `packageManager`, then `pnpm exec vite build`; pnpm's output
is shown as it runs, and a failure adds one line saying what failed. It reads
`.xor/build/project.js`, refuses one over 8 MiB, gets a deploy credential with the operator
credential, uploads the bundle, and reads the version every second, up to 600 times, until it runs
or was refused. The answer is one line per change that waits for a tenant admin, with host,
credential kind, endpoint, method, path, effect, facts and where each travels, or what a tool may
call, and a warning when the project has 1 tenant admin. A refused version makes `xor` exit 1.
Interface: `deploy`, `answer`, `runs`, `Ports`, `Target`, and the adapters `Pnpm`, `PlatformApi`
and `Sleep`.

## Contracts

It reads the operation and deploy APIs; it owns none.

## Tests

`cargo nextest run -p cli`: the use cases with in-memory keychains, files and platforms; the
answer's text and `project.json`; the wire types against the documents' examples; the API adapters
against a stand-in platform; and the pnpm adapter with a stand-in program. `moon run repo:e2e`
runs `tests/e2e_deploy.rs`: on the local stack, `xor login`, `xor projects create` and three
deploys of the end-to-end project (first, unchanged, host changed). Its `xor login` keeps the
stack's address in the system's keychain and makes it the current platform.
