# examples

Project codebases a builder copies to start a project, each showing one feature of Xor at its own
level, and no two showing the same. `xor init` copies them as templates from `main` of
`aikuora/xor`, so a change merged here reaches the next `xor init` with no release of anything.
They serve flow 2, deploying a project.

| Example | The feature it shows |
|---|---|
| [starter](starter/xor) | A tool reads an external system with a credential it never sees: who the GitHub account is. `xor init` copies it when no template is named |
| [notes](notes/xor) | A write whose value travels as a declared fact, the value an approval shows: adding a note |

## How it works

`examples/<name>/xor/` is the `xor/` folder a builder gets from that example: its `package.json`
names its entry file as `main`, the Node range and pnpm version it runs with, and `@aikuora/xor`
with Vite, which `xor deploy` runs, and its `description` says the feature the example shows, the
line `xor init --template` lists it with.

An example is never tagged, released or published. Its `package.json` carries its own `version`,
raised when the example gains or loses something, and names the range of `@aikuora/xor` it is
written for, `^0.1.0`. No version of `@aikuora/xor` is published yet, so until one is, a copied
example installs only with the override below. In this repository, `pnpm-workspace.yaml` overrides
`@aikuora/xor` with `workspace:*`, so each example builds with the SDK of the same commit while its
`package.json` keeps its range.

Until `@aikuora/xor` is published, a builder tries an example with the same kind of override in
their own repository, pointing to this repository's SDK after `pnpm --filter @aikuora/xor run
build`, without editing the copied files: a `pnpm-workspace.yaml` beside `xor/` with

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

`moon run repo:typecheck` checks every example against the SDK of the same commit, and `moon run
repo:e2e` deploys each one, as a project of its own, on the local stack (`cli/tests/e2e_deploy.rs`).
