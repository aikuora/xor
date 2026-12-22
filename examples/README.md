# examples

Project codebases a builder copies to start a project, each showing one feature of Xor at its own
level, and no two showing the same. `xor init` copies them as templates from `main` of
`aikuora/xor`, so a change merged here reaches the next `xor init` with no release of anything.
They serve flow 2, deploying a project.

| Example | The feature it shows |
|---|---|
| [starter](starter/xor) | A tool reads an external system with a credential it never sees: who the GitHub account is. `xor init` copies it when no template is named |
| [notes](notes/README.md) | An agent that adds and lists notes: its write's text travels as a declared fact, the value an approval shows. Its web app signs an end user in at the project's provider, and its server trades their ID token for a platform token with the app's secret, so they talk to the agent as themselves and approve each write it asks for from the exact effect the platform shows. A project admin adds the app in console by its client id at the provider; the secret console shows them then goes in the file `NOTES_APP_SECRET_FILE` names, on the app's server |

## How it works

`examples/<name>/xor/` is the `xor/` folder a builder gets from that example, and
`examples/<name>/apps/` holds the apps an example talks to its project with, each with its own
`package.json`, which a builder copies beside `xor/` themselves, since `xor init` copies only
`xor/`. The `xor/` folder's `package.json` names its entry file as `main`, the Node range it runs
with, and `@aikuora/xor` with Vite, which `xor deploy` runs, and its `description` says the feature
the example shows, the line `xor init --template` lists it with. An example pins no pnpm version
(`packageManager`), so a builder installs it with the pnpm they have: pnpm 10 cannot switch to a
pinned pnpm 12.

An example is never tagged, released or published. Its `xor/package.json` carries its own `version`,
raised when the example gains or loses something, and names the range of `@aikuora/xor` it is
written for, as each of its apps does: `^0.2.0` in `notes` and `^0.1.0` in `starter`. A published
version or the SDK's next release must satisfy it, so a copy installs as it is: an example that
uses what the SDK has on `main` but has not published asks for that next release, and a fresh copy
of it cannot install until that release is published
([how it is worked out](../docs/releases.md#examples-written-for-the-next-release)).
In this repository, `pnpm-workspace.yaml` overrides `@aikuora/xor` with `workspace:*`, so each
example builds with the SDK of the same commit while its `package.json` keeps its range; so does
each app.

To try an example with an SDK not published yet, this repository's own, a builder uses the same
kind of override in their own repository, pointing to this repository's SDK after `pnpm --filter
@aikuora/xor run build`, without editing the copied files: a `pnpm-workspace.yaml` beside `xor/`
with

```yaml
packages:
  - "xor"
overrides:
  "@aikuora/xor": "link:<this repository>/sdk/typescript"
```

## Contracts

Each example writes the project format, `contracts/external/project.schema.json`, through
`@aikuora/xor`; it owns none.

## Tests

`moon run repo:typecheck` checks every example and its apps against the SDK of the same commit,
`moon run repo:notes-web-test` runs the notes web app's tests, its server's against stand-ins of
the provider and the platform,
`moon run repo:e2e` deploys each one, as a project of its own, on the local stack
(`cli/tests/e2e_deploy.rs`), and `moon run repo:published` fails on an example without a version of
its own or whose range of `@aikuora/xor` neither a published version nor the SDK's next release
satisfies.
