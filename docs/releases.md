# How is the TypeScript SDK released?

`@aikuora/xor`, the SDK in `sdk/typescript`, is released by release-please and published to npm by
the `release` workflow, which a maintainer starts by hand. The repository holds no npm token: npm
trusts that workflow, and every version it publishes carries npm provenance that ties it to the run
that built it. It is the only component of this repository released so far.

## From a merged change to a published version

| Step | Who | What happens |
|---|---|---|
| A pull request touching `sdk/typescript` merges into `main` | A maintainer | The `release-please` job of `main.yml`, acting as a GitHub App, opens or updates the one release pull request, `chore: release main`, with the SDK's next version in `package.json` and its entry in `sdk/typescript/CHANGELOG.md`. The App's token makes the pull request's CI run |
| The release pull request merges | A maintainer | release-please tags the commit `sdk-typescript-v<version>` and creates its GitHub Release as a draft. Nothing is published, since no workflow runs on a tag or a Release |
| The `release` workflow runs | A maintainer starts it from that tag | `suite` stops at once if the commit carries no `sdk-typescript-v*` tag, then runs every check and test, the containers' and end-to-end tests included; only if it passes, `sdk` checks that `package.json` holds the tag's version, runs `npm publish` with npm's trusted publishing and provenance, and publishes the draft Release |

If the suite fails, nothing is published and the Release stays a draft; the fix ships as the next
version. To find out before a release whether the suite passes on its runner, a maintainer starts
the `release` workflow from a branch instead of a tag: the same suite runs, and `sdk` is skipped.

```sh
gh workflow run release.yml --repo aikuora/xor --ref main
```

## Versions and the changelog

Only commits that touch `sdk/typescript` count. Below 1.0, `feat` raises the minor version; `fix`,
`perf` and `revert` raise the patch; a breaking change (`feat!`, or a `BREAKING CHANGE:` footer) also
raises the minor (`bump-minor-pre-major`); `refactor`, `docs`, `test`, `build`, `ci` and `chore`
raise nothing. The changelog lists them under Features, Bug Fixes, Performance and Reverts.

`release-please-config.json` holds these settings, and `.release-please-manifest.json` the last
released version. It starts at `0.0.0` with `initial-version` set to `0.1.0`: release-please would
read any other version that has no tag as an earlier release, and propose the version after it.

## What GitHub and npm hold

| Where | Name | What it is |
|---|---|---|
| The repository's Actions variables | `RELEASE_APP_CLIENT_ID` | The client ID of the GitHub App release-please acts as, installed only on this repository, with Contents, Pull requests and Issues read and write |
| The repository's Actions secrets | `RELEASE_APP_PRIVATE_KEY` | That App's private key, replaced every year |
| `@aikuora/xor`'s settings on npm | Trusted publisher | GitHub Actions, `aikuora/xor`, workflow `release.yml`, allowed to run `npm publish`; renaming the workflow breaks it, and npm reports that only when a publish fails |

## Checking a published version

```sh
npm view @aikuora/xor versions
npm view @aikuora/xor@0.1.0 dist.attestations
cd "$(mktemp -d)" && npm init -y >/dev/null && npm install @aikuora/xor && npm audit signatures
```

The second command shows the version's provenance attestation, and the third verifies the
signatures and attestations of everything installed.
