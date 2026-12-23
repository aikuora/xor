# console

The web app where a project admin governed one deployed project: they approved what each version
asks the AI to do in other systems, entered each system's key and each declared model provider's
key, sealed in their browser, revoked an action or a key, and added or removed the apps whose users
sign in to talk to the project's AI. It was written for the engine's cookie session, which the
engine no longer has, and `conductor` serves it no more: the engine is headless, and a project
admin governs through the governance API with a governance client. It stays here, building and
passing its tests against the frozen platform API it was written for, until it leaves this
repository; its pages below are what it was built to show, under `/console/<project id>/`.

## Pages

| Page | Address under `/console/<project id>/` | What it shows |
|---|---|---|
| Invitation | `invitations/<token>` | The role, and a sign-in at each of the project's providers that redeems the invitation |
| Sign-in | any, without a session | A sign-in at each of the project's providers |
| Refused | `?refused=<reason>` | Why a sign-in opened nothing: `sign-in`, `provider`, `not-admin`, `limited` or `act` |
| Overview | (the project's address) | The project's moment: nothing deployed, the first visit, what needs the person, or a normal day; where the AI reaches |
| Systems | `systems` | Each system the AI reaches, with what it may do there, what waits, and its key; then each model provider the running version declares, by its name with its kind, and its own key |
| System | `systems/<connector>` | One system's actions with what each sends and the builder's words, and its key: entered, replaced, revoked |
| Key sealed | `systems/<connector>/sealed` | A key once sealed |
| Model provider | `models/<provider>` | One declared model provider, its kind and the API Xor calls, and its key: entered, replaced, revoked |
| Model key sealed | `models/<provider>/sealed` | A model provider's key once sealed |
| Versions | `versions` | Each version, newest first: running, replaced or refused, what it asked, who approved it, and for the running one its model providers and where each key stands |
| Review | `approve` | What the newest version asks, system by system, and one decision for all of it |
| Approved | `approved/<version>` | Who approved the version, and the keys left to enter |
| Apps | `apps` | Each provider the project trusts, with the client ids of the apps whose users sign in there, who added each and when; removing one |
| Add an app | `apps/add?issuer=<issuer>` | An app's client id at that provider, checked before it is asked for, and why the platform refused it |
| Act | `?act=<act id>` | Where the browser comes back once the person signed in again for an act; for an app added, its secret, shown this once |

The inbox is a sheet over every section: what needs a project admin, each item leading to its own
page, and what was already done.

## How it works

Every value comes from the platform API as `console` was written for it, through a client orval
generates when `console` is built or tested, into `src/api/generated/`, never committed. It reads
`contract/platform.openapi.json`, a copy of the platform API from before its governance routes moved
into the governance API, `contracts/external/governance.openapi.json`, with the same paths and
bodies; only its reference to the sealed credential's format names that file from where the copy
lies. The copy is never changed: `console` keeps compiling and passing its tests against it, though the
engine no longer answers its session's routes, and it goes when `console` leaves this repository,
since teaching `console` governance tokens would be work done twice. A section's route reads the session, the version that waits, the
Grants, the connectors' credentials, the model providers' keys and the versions at once, and maps
them in `src/project/model.ts` into systems, model provider keys, what needs the person and the
overview's moment. The apps' pages read the apps alone, each time one opens, since no other page
draws them. A model provider's pages sit under `models/`, apart from the systems', so a
provider named like a connector keeps its own page and key; two providers of one kind hold a key
each.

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

Approving, entering a key and revoking a key, a connector's or a model provider's, and adding or
removing an app, each ask the person to sign in again at their provider: the act is asked for, its id and what it is about are
kept in the tab's `sessionStorage` (for a key, the project's public key, its id and the act's ticket
the platform answered, never the key), and the browser comes back to `?act=<id>` to perform it
within 5 minutes. An app is added on the page the browser comes back to, which shows the secret
the platform answered, from the page's memory alone, never kept in `sessionStorage` or the
address, and with a button that puts it on the clipboard; read again, the page has no secret to
show. The platform refuses a client id another project lists, or the project's own client at
that provider, only then, naming which in its answer's `reason`, so the page goes back to the
form with the client id and why; a refusal that names no reason is shown as any act's.
Revoking one action
needs no new sign-in; its revocation id is kept the same way, so a page read again still follows it
until it is confirmed.

A key stays in the page's memory only. `src/sealing/` seals it with HPKE (`hpke`), in base mode
with DHKEM(X25519, HKDF-SHA256), HKDF-SHA256 and AES-128-GCM, for the project's public key, with
the canonical `info` of `{format, kind, name, project, purpose, ticket}` that `vault` computes again
to open it, in the format of `contracts/external/sealed.schema.json`: for a connector's credential
`purpose` is `connector`, `name` the connector's and there is no `kind`; for a model provider's key
`purpose` is `model`, `name` the provider's, and `kind` its kind, which the sealed object names too.
The act's payload is that sealed object alone, and the field is cleared once it is sealed, whatever
the platform answers.

What a builder wrote, a tool's description among it, is drawn as React text, never as markup, and
the lint refuses a component that sets markup from a string. The build writes every asset as a file
of its own, scripts and styles included, so the page could run under a content security policy
with no inline script or style, no `eval`, no `data:` source, and Trusted Types with no policy.

## How to run it

```sh
moon run repo:console-test
moon run repo:console-build
```

`moon run repo:typecheck` checks it against the client generated from the frozen contract. No
local run serves it, and it has no end-to-end test any more.
