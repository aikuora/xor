# How is the TypeScript SDK released?

`@aikuora/xor`, the SDK in `sdk/typescript`, is released by release-please and published to npm by
the `release` workflow, which the SDK's release tag starts on its own: merging the release pull
request is the only step. The repository holds no npm token: npm trusts that workflow, and every
version it publishes carries npm provenance that ties it to the run that built it. It is the only
component of this repository released so far.

## From a merged change to a published version

| Step | Who | What happens |
|---|---|---|
| A pull request touching `sdk/typescript` merges into `main` | A maintainer | The `release-please` job of `main.yml`, acting as a GitHub App, opens or updates the one release pull request, `chore: release main`, with the SDK's next version in `package.json` and its entry in `sdk/typescript/CHANGELOG.md`. The App's token makes the pull request's CI run |
| The release pull request merges | A maintainer | release-please, acting as the same App, tags the commit `sdk-typescript-v<version>` and creates its GitHub Release as a draft. Nothing is published yet |
| The `release` workflow runs | The tag push starts it, once for each tag | `suite` runs every check and test, the containers' and end-to-end tests included; only if it passes, `sdk` checks that `package.json` holds the tag's version, runs `npm publish` with npm's trusted publishing and provenance, and publishes the draft Release |

The tags start the workflow because release-please pushes them with the App's token: a tag pushed
with a workflow's own `GITHUB_TOKEN` would start no workflow. Each tag is its own push, so when one
merge tags several components, each tag starts its own run, which runs the whole suite and
publishes only the component its tag names. Runs of the same tag never overlap and a run in
progress is never cancelled, and npm refuses a version that is already published, so no version is
published twice. `sdk` also checks that the tag's draft Release exists before it publishes anything.

If the suite fails, nothing is published and the Release stays a draft; the fix ships as the next
version.

A component released later adds its tag pattern to the `tags` of `release.yml` and its own publish
job, which runs only after `suite` and only on its own tag. The CLI's cargo-dist jobs are such a
job: written in this workflow, they build the binaries with dist and upload them to the draft
Release release-please created, which is published only at the end of this workflow. dist's `ci`
setting stays unset, so dist generates no workflow and creates or publishes no Release of its own:
its workflow would also be named `release.yml`, replacing this one and the trusted publisher's
match, and would be a second trigger on the tags.

## Versions and the changelog

Only commits that touch `sdk/typescript` count. Below 1.0, `feat` raises the minor version; `fix`,
`perf` and `revert` raise the patch; a breaking change (`feat!`, or a `BREAKING CHANGE:` footer) also
raises the minor (`bump-minor-pre-major`); `refactor`, `docs`, `test`, `build`, `ci` and `chore`
raise nothing. The changelog lists them under Features, Bug Fixes, Performance and Reverts.

`release-please-config.json` holds these settings, and `.release-please-manifest.json` the last
released version, `0.1.0` for the SDK; before the first release it held `0.0.0`, with
`initial-version` set to `0.1.0`, since release-please reads any other version that has no tag as
an earlier release, and proposes the version after it.

## Examples written for the next release

An example in `examples/` names the range of `@aikuora/xor` it is written for, and
`moon run repo:published` accepts a range that a published version or the SDK's next release
satisfies (a caret range `^X.Y.Z` or an exact version; a range of any other form only by the
registry). It works that version out from git as release-please will:

- It starts from the version `.release-please-manifest.json` holds for `sdk/typescript`, the
  package whose `package-name` is `@aikuora/xor` in `release-please-config.json`, and its tag
  `sdk-typescript-v<version>`, which must be reachable from the commit judged.
- It reads the commits after that tag that change a file under `sdk/typescript/`, merge commits
  left out, as release-please's `node` release type reads them: a conventional commit's type, and
  a breaking change by `!` or by a `BREAKING CHANGE:` or `BREAKING-CHANGE:` footer. A message in
  any other form counts for nothing.
- It applies the rules of [Versions and the changelog](#versions-and-the-changelog), read from
  `release-please-config.json`: its `changelog-sections`, `bump-minor-pre-major` and
  `bump-patch-for-minor-pre-major`, a package's own setting before the top-level one. From 1.0, a
  breaking change raises the major and `feat` the minor. Without a commit of a type the changelog
  shows or a breaking change, there is no next release.
- When the manifest's version has no tag yet, as in the release pull request, or its tag is on the
  commit judged, as in the `release` run that tag starts, that version is the next release.

The check needs git's whole history and the SDK's tags; `pull-request.yml` and `release.yml` check
out with `fetch-depth: 0`, which fetches both. On a shallow clone, with no reachable tag of the SDK
or without git, it judges nothing and fails, saying why, as when the registry cannot be reached.

So an example can ask for what the SDK has on `main` but has not published: from the merge of such
a change until a maintainer merges the release pull request and the `release` workflow publishes
that version, a fresh copy of the example cannot install.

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
