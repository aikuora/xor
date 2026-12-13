# Contributing

The code is open source under the Apache-2.0 license, and anyone can read and audit it from the
first day. Until the first public release, Issues are disabled and pull requests are limited to
collaborators, through GitHub's interaction limits, renewed every 6 months.

## How a change is proposed

1. Branch from an updated `main`. A change enters `main` only through a pull request whose CI
   passed and that is up to date with `main`, squashed into one commit: its subject is the pull
   request's title (point 5), followed by GitHub with the pull request's number, and its body lists
   the branch's commits. Which checks run on a pull request, on `main`, every night and on a
   release is in [docs/checks.md](docs/checks.md#when-it-runs).
2. Install the tools and the git hooks with the setup command of [README.md](README.md), and keep
   every check passing: `moon run repo:check`.
3. Write each commit as a Conventional Commit of type build, chore, ci, docs, feat, fix, perf,
   refactor, revert or test, with no scope and no line over 72 characters, whose body explains why
   the change exists; the commit-msg hook checks it with `committed`. A commit
   names no ticket and no author, since the repository is public.
4. Sign off every commit of an outside contribution with the Developer Certificate of Origin
   (<https://developercertificate.org>): `git commit -s`. The sign-off line is the one place where a
   commit names its author, because the certificate requires it.
5. Open the pull request with a Conventional Commit title whose type is the highest among its
   commits, with `!` if any breaks compatibility, short enough that with the ` (#N)` GitHub appends
   it fits in 72 characters (about 66), and fill every section of its template. The CI checks the
   title with `committed.toml`.

A pull request from a fork is code no one has reviewed: its CI runs without secrets, GitHub asks a
maintainer to allow the first run of each new contributor, and a maintainer merges it by hand, or
closes it, after reading it.
