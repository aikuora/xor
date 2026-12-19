# console

The web app where a project admin governs one deployed project: they approve what each version asks
the AI to do in other systems, enter each system's key, sealed in their browser, and revoke an
action or a key. `conductor` serves its build from the platform's address under `/console/`, each
project's pages at `/console/<project id>/`, under a content security policy that allows nothing
but the page's own files.

## Pages

| Page | Address under `/console/<project id>/` | What it shows |
|---|---|---|
| Invitation | `invitations/<token>` | The role, and a sign-in at each of the project's providers that redeems the invitation |
| Sign-in | any, without a session | A sign-in at each of the project's providers |
| Refused | `?refused=<reason>` | Why a sign-in opened nothing: `sign-in`, `provider`, `not-admin`, `limited` or `act` |
| Overview | (the project's address) | The project's moment: nothing deployed, the first visit, what needs the person, or a normal day; where the AI reaches |
| Systems | `systems` | Each system the AI reaches, with what it may do there, what waits, and its key |
| System | `systems/<connector>` | One system's actions with what each sends and the builder's words, and its key: entered, replaced, revoked |
| Key sealed | `systems/<connector>/sealed` | A key once sealed |
| Versions | `versions` | Each version, newest first: running, replaced or refused, what it asked, and who approved it |
| Review | `approve` | What the newest version asks, system by system, and one decision for all of it |
| Approved | `approved/<version>` | Who approved the version, and the keys left to enter |
| Act | `?act=<act id>` | Where the browser comes back once the person signed in again for an act |

The inbox is a sheet over every section: what needs a project admin, each item leading to its own
page, and what was already done.

## How it works

Every value comes from the platform API, `contracts/external/platform.openapi.json`, through a
client orval generates from it when `console` is built or tested, into `src/api/generated/`, never
committed: the two cannot differ. A section's route reads the session, the version that waits, the
Grants, the connectors' credentials and the versions at once, and maps them in `src/project/model.ts`
into systems, what needs the person and the overview's moment.

```mermaid
sequenceDiagram
  participant B as Browser
  participant C as conductor
  participant P as Provider
  B->>C: POST acts (what the act is about)
  C-->>B: act id, its sign-in, and for a key the ticket and the project's public key
  Note over B: sessionStorage keeps the act's id and what it is about
  B->>P: sign in again
  P-->>C: callback
  C-->>B: 303 to /console/<project>/?act=<id>
  B->>C: POST acts/<id>/perform, with the key sealed in this browser
```

Approving, entering a key and revoking a key each ask the person to sign in again at their
provider: the act is asked for, its id and what it is about are kept in the tab's `sessionStorage`
(for a key, the project's public key, its id and the act's ticket the platform answered, never the
key), and the browser comes back to `?act=<id>` to perform it within 5 minutes. Revoking one action
needs no new sign-in; its revocation id is kept the same way, so a page read again still follows it
until it is confirmed.

A key stays in the page's memory only. `src/sealing/` seals it with HPKE (`hpke`), in base mode
with DHKEM(X25519, HKDF-SHA256), HKDF-SHA256 and AES-128-GCM, for the project's public key, with
the canonical `info` of `{format, project, purpose: "connector", name, ticket}` that `vault`
computes again to open it, in the format of `contracts/external/sealed.schema.json`; the field is
cleared once it is sealed, whatever the platform answers.

What a builder wrote, a tool's description among it, is drawn as React text, never as markup, and
the lint refuses a component that sets markup from a string. The build writes every asset as a file
of its own, scripts and styles included, so the page runs under `conductor`'s policy: no inline
script or style, no `eval`, no `data:` source, and Trusted Types with no policy.

## How to run it

```sh
moon run repo:console-test
moon run repo:console-build
moon run local:up
```

`moon run local:up` builds `console` first and `conductor` serves it at
`<platform>/console/<project id>/`; the root README says how to create a project and sign in.
`moon run repo:typecheck` checks it against the client generated from the contract.
