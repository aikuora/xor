# console

The web app where a project admin governs one deployed project: they approve what each version asks
the AI to do in other systems, enter each system's key and each declared model provider's key,
sealed in their browser, and revoke an action or a key. `conductor` serves its build from the platform's address under `/console/`, each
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
| Act | `?act=<act id>` | Where the browser comes back once the person signed in again for an act |

The inbox is a sheet over every section: what needs a project admin, each item leading to its own
page, and what was already done.

## How it works

Every value comes from the platform API, `contracts/external/platform.openapi.json`, through a
client orval generates from it when `console` is built or tested, into `src/api/generated/`, never
committed: the two cannot differ. A section's route reads the session, the version that waits, the
Grants, the connectors' credentials, the model providers' keys and the versions at once, and maps
them in `src/project/model.ts` into systems, model provider keys, what needs the person and the
overview's moment. A model provider's pages sit under `models/`, apart from the systems', so a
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

Approving, entering a key and revoking a key, a connector's or a model provider's, each ask the
person to sign in again at their provider: the act is asked for, its id and what it is about are
kept in the tab's `sessionStorage` (for a key, the project's public key, its id and the act's ticket
the platform answered, never the key), and the browser comes back to `?act=<id>` to perform it
within 5 minutes. Revoking one action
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
it after the walking skeleton's tests, with `console`'s build, `target/debug/xor`, the SDK's build
and Playwright's Chromium (`moon run repo:browsers`); alone, against a stack it starts itself, it
runs with `pnpm --filter console run e2e`. It:

1. signs `xor` in, creates a project trusting the stack's Dex with the client secret on standard
   input, deploys `examples/notes`, which says its model provider `anthropic` needs a key, and
   places its component with `run.sh tool`;
2. redeems the invitation at Dex: the page comes with its content security policy, no framing and
   its opener policy, the browser holds only the HttpOnly session cookie and no token, and the
   person is known by issuer and subject; the link then works no more, and Dex's user who is never a
   project admin is refused at the console's address, without a session or a person;
3. approves version 1's changes as shown, signing in again at Dex: the `add_note` call refused
   before now waits for its approval, and a second deploy waits for no one;
4. enters the notes API key `run.sh` made for the stack, signing in again, sealed in the page and
   kept nowhere in it;
5. makes an approved call of `add_note` through the platform API, which reaches the notes API with
   that key, as the note the API keeps says, and the call's answer does not show it;
6. enters a key made for the run for the provider `anthropic`, signing in again, sealed in the
   page; a third deploy no longer says it needs a key;
7. talks to the agent `assistant` through `@aikuora/xor/client`, each answer scripted at the test
   model provider with the usage it reports (`agents.ts`, `talk.ts`, `model.ts`): `add a note`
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
8. revokes the model key, signing in again, until console shows it confirmed; the next turn ends
   `key_revoked` and no model call leaves;
9. revokes the notes API key, signing in again, until console shows the revocation confirmed; a
   call approved afterwards fails and reaches nothing, and the record names who redeemed, approved,
   entered both keys and revoked them, and the revocation behind the refused call;
10. signs out, sees the copied session cookie refused, and signs in again at the console's address;
11. waits until the session expires, sees its cookie refused and console ask for a sign-in, and
    signs in again;
12. searches every container's log, OpenBao's audit log, both databases' rows, the sessions'
    events, the record's content, the runs' inputs, every answer the platform API and the session
    stream gave and every prompt the model received for both keys, and those answers for a token,
    and fails on any content-security-policy violation a page reported, as an event or on its
    console.

With `XOR_E2E_MEASURE=1` it also opens 50 sessions that each ask `list my notes` at once, twice in
a row (`first`, when `sandbox` may still have to start the project's process and load its tools,
and `again`), and prints and writes to `target/e2e/console/latency.json` the time the platform added
per tool call (`latency.ts`), as p50, p95 and the most, in milliseconds: from each model step's outcome to its run made, from then to its call recorded just
before `egress` opens the key and sends it, and from then to the notes API receiving it (`GET
/reads` of the notes API, paired with the calls in the order both happened, since every list is the
same request), and their sum, which also holds the tool's own code up to its call.

The key is one the notes API accepts and `vault`'s configuration never holds, so a call that carried
it used the one sealed in the browser.
