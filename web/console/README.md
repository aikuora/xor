# console

The web app where a project admin governs one deployed project: they approve what each version asks
the AI to do in other systems, enter each system's key and each declared model provider's key,
sealed in their browser, revoke an action or a key, and add or remove the apps whose users sign in
to talk to the project's AI. `conductor` serves its build from the platform's address under `/console/`, each
project's pages at `/console/<project id>/`, under a content security policy that allows nothing
but the page's own files.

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
lies. The copy is never changed: `console` keeps compiling and passing its tests against it while
the engine keeps those paths and bodies, and it goes when `console` leaves this repository, since
teaching `console` governance tokens would be work done twice. A section's route reads the session, the version that waits, the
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

## End-to-end test

`tests/e2e/governs.test.ts` drives Chromium with Playwright over the local stack, which it starts
with `deploy/local/run.sh` under a Compose project of its own, `xor-e2e-console-<pid>`, with console
sessions lasting 60 seconds and `egress` reading a model's answer for 45 seconds
(`XOR_MODEL_CALL_TIME`), and removes when it ends, whatever the outcome. `moon run repo:e2e` runs
it after the CLI's deploy test and the engine's own (`services/conductor/tests/e2e`), whose stack
helper it shares, with `console`'s build, the notes web app's build,
`target/debug/xor`, the SDK's build and Playwright's Chromium (`moon run repo:browsers`); alone,
against a stack it starts itself, it runs with `pnpm --filter console run e2e`. Its helpers that
need no browser are that package's, which the engine's own test shares: `agents.ts`, `talk.ts`,
`sessions.ts`, `model.ts`, `calls.ts`, `app.ts`, `usage.ts`, `walls.ts` with `probe.mjs`,
`search.ts`, `latency.ts`, `measure.ts`, and the turns and notes of `notes.ts`; `browser.ts`, the
chat of `notes.ts`, and `xor.ts`, which also deploys the changed copy of the example the
measurement compiles again, stay here. It:

1. signs `xor` in, creates a project trusting the stack's Dex with the client secret on standard
   input, and deploys `examples/notes`, which says its model provider `anthropic` needs a key and
   whose runs load the component its build kept;
2. redeems the invitation at Dex: the page comes with its content security policy, no framing and
   its opener policy, the browser holds only the HttpOnly session cookie and no token, and the
   person is known by issuer and subject; the link then works no more, and Dex's user who is never a
   project admin is refused at the console's address, without a session or a person;
3. adds the test app on the Apps page, signing in again, which shows the app's secret once, and
   conductor keeps only its hash, with the project admin who added it;
4. approves version 1's changes as shown, signing in again at Dex: the `add_note` call refused
   before now waits for its approval, and a second deploy waits for no one;
5. enters the notes API key `run.sh` made for the stack, signing in again, sealed in the page and
   kept nowhere in it;
6. makes an approved call of `add_note` through the platform API, which reaches the notes API with
   that key, as the note the API keeps says, and the call's answer does not show it;
7. enters a key made for the run for the provider `anthropic`, signing in again, sealed in the
   page; a third deploy no longer says it needs a key;
8. talks to the agent `assistant` through the platform API's sessions, each answer scripted at
   the test model provider with the usage it reports (`agents.ts`, `talk.ts`, `model.ts`): `add a note`
   picks `add_note`, which waits for its approval until the platform API gives it, and the turn
   ends answered with the note kept; `list my notes` runs `list_notes` at once; in another session,
   a model a note tells to write asks for `add_note`, which still waits, and nothing is written; a
   client that drops its stream mid-answer and connects again after its last event gets every
   durable event once; `conductor` stopped while an answer streams comes back, the stream
   reconnects by itself, and the turn reads the answer `egress` recorded, the model asked once;
   `egress` killed while another streams leaves the call uncertain, the app told to drop its text
   (`attempt_dropped`) and the model asked again; every answered model call has the usage the model
   reported and every usage row one answered call, none for the uncertain one; every model call
   carried the entered key and no prompt holds either key;
9. adds the notes web app on the Apps page the same way, and gives it the secret the page showed
   once on `run.sh app-secret`'s input, which starts it;
10. signs Dex's user who is no project admin in to the notes app through Dex (`notes.ts`): its
    pages come with console's content security policy, and the browser holds only the app's
    HttpOnly session cookie and no token;
11. as that end user, asks the agent to add the note `hello`: the chat's approval card names the
    note's text, and its details show `POST https://api.notes.example/notes`, the effect the
    waiting event's tree holds; nothing reaches the notes API until they approve, then one note
    `hello` does, and the agent answers;
12. asks for a second note and rejects it: nothing reaches the notes API, the card says nothing
    was sent, and the agent says it was not done;
13. reconciles the usage the operation API answers for the project over the flow with the record
    (`usage.ts`): each meter and kind's total, and each person's, with 0 difference, each tool
    call and external call counted once, each attempt of a run with its compute row and no other,
    and no usage row without its entry or for another person;
14. revokes the model key, signing in again, until console shows it confirmed; the next turn ends
    `key_revoked` and no model call leaves;
15. revokes the notes API key, signing in again, until console shows the revocation confirmed; a
    call approved afterwards fails and reaches nothing, and the record names who redeemed, added
    both apps, approved, entered both keys and revoked them, the end user whose call was refused
    before any Grant, and the revocation behind the refused call;
16. signs out, sees the copied session cookie refused, and signs in again at the console's address;
17. waits until the session expires, sees its cookie refused and console ask for a sign-in, and
    signs in again;
18. searches every container's log, the notes app's included, OpenBao's audit log, every container's
    configuration but the notes API's, both databases' rows, the sessions' events, the record's
    content, the runs' inputs, the steps' facts, every answer the platform API, the session stream,
    console and the notes app gave, but the two that showed an app's secret, the acknowledgements of
    the end user's two messages, whose body the app's page never reads, read again by sending each
    message again by its id, and every prompt the model received (`search.ts`): for both keys and
    both apps' secrets, raw and in each encoding an echo could carry them in; for the key conductor
    signs platform tokens with, as its file holds it and as its 32 bytes in hex, base64 and
    base64url; and for the header every platform token begins with, whose key id is that key's and
    among those conductor publishes; only conductor mounts the key's file, no answer holds a token,
    and it fails on any content-security-policy violation a page of console or of the notes app
    reported, as an event or on its console.

With `XOR_E2E_MEASURE=1` it also opens 50 sessions that each ask `list my notes` at once, twice in
a row (`first`, when `sandbox` may still have to start the project's process and load its tools,
and `again`), and prints and writes to `target/e2e/console/latency.json` the time the platform added
per tool call (`latency.ts`), as p50, p95 and the most, in milliseconds: from each model step's outcome to its run made, from then to its call recorded just
before `egress` opens the key and sends it, and from then to the notes API receiving it (`GET
/reads` of the notes API, paired with the calls in the order both happened, since every list is the
same request), and their sum, which also holds the tool's own code up to its call. It then prints
and writes to `target/e2e/console/measured.json` (`measure.ts`), each as p50, p95 and the most, in
milliseconds: 50 token exchanges one after another, from the test app sending its end user's ID
token to holding the platform token, `conductor`'s round trip to `egress` for Dex's key set
included; 50 writes the app asks for at once and approves at once once all wait, once with the
project's process gone before each part and once right after, from each request to the write's
step saved and from each approval to the note reaching the notes API, both with the platform
token's check and the second with the replay's start; `sandbox`'s start of each of four runs that
alternate between two versions across the process's restarts, after a deploy of a copy of the
example whose tool's words differ, so each compiles its component again; and how long `run.sh up`
and `run.sh app-secret` took. A write that fails in a measured round fails that measurement,
naming each failed call with where its run spent its time.

The key is one the notes API accepts and `vault`'s configuration never holds, so a call that carried
it used the one sealed in the browser.
