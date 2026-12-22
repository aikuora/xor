# conductor

The decider: it governs tool calls, hands each approved run to `sandbox` once, and records every
external call before `egress` sends it. It also makes the operator's projects with the OIDC
providers they trust, passes each provider's client secret, sealed by the operator's tool, to
`vault` unopened, makes the credentials that let a builder deploy a project, keeps each version a
builder deploys with the manifest its build read, and answers what waits for a project admin. It
signs a project's admins in to `console` at the project's OIDC providers, through `egress`, keeps
their sessions, and serves `console`'s files. A project admin governs there: they approve a
version's changes, which writes the Grants, enter each connector's credential, sealed in the
browser and passed to `vault` unopened, and revoke a Grant or a credential, after which no call
they allowed is recorded or sent. It keeps an app's sessions with the agents of a project's newest
version and takes each turn through the model and the tools it chooses. It serves flow 1, the
governed write, the start of flow 2, the
deploy, flow 3, a project admin's sign-in, and what a project admin governs in console.

## How it works

`conductor migrate` runs the embedded migrations as the role that owns the tables. `conductor
install`, connected as the application role, makes the operator's credential at first start and
prints it, the only time it is shown; Compose runs it after the migrations. `conductor serve`
serves the platform API (`XOR_CONDUCTOR_PLATFORM_ADDRESS`, `0.0.0.0:8080` by default) and
the internal APIs for the platform's own units (`XOR_CONDUCTOR_INTERNAL_ADDRESS`, `0.0.0.0:8081`),
connected as the application role (`XOR_CONDUCTOR_DATABASE_URL`), which owns nothing and cannot
bypass row-level security. Each query runs in a transaction that sets `xor.project_id`, so it sees
only its project's rows. What a project admin does and its record entry commit together: the
module that does it begins one transaction (`Work`), each module writes its own rows in it through
its ports, and it commits once, so neither is ever kept without the other. It reaches `vault` at `XOR_CONDUCTOR_VAULT_URL` with its service key, read
from the file `XOR_CONDUCTOR_VAULT_KEY_FILE` (a Compose secret), never from the environment
itself, and `egress`'s outbound requests API at `XOR_CONDUCTOR_EGRESS_URL`, its only way to the
OIDC providers. `XOR_CONDUCTOR_PUBLIC_URL` is the platform's origin as a browser reaches it, https,
or http only on `localhost`, `127.0.0.1` or `[::1]`, since a browser keeps `__Host-` cookies only
from a secure origin; the provider sends the browser back to its `/v1/sign-in/callback`, and every
console request that changes something must come from it. `XOR_CONDUCTOR_SESSION_LIFETIME` is how
long a console session lasts, such as `90s`, `30m` or `12h`, positive and at most `12h`, the
default. `XOR_CONDUCTOR_MODEL_CALL_TIME` is how long `egress` reads a model's answer, as
`egress`'s own `XOR_EGRESS_MODEL_CALL_TIME` sets it, which it must equal: positive and at most
`600s`, the default; `conductor` takes a model call recorded longer ago than that and three of
`link`'s call time limits for lost. Only a test that waits for a lost call shortens it. `XOR_CONDUCTOR_CONSOLE_DIR` is the folder of `console`'s build, read whole at start and
served under `/console/`; without it no console is served. `XOR_CONDUCTOR_LOCAL_ISSUERS=true` lets a
project trust an `http://localhost` issuer, such as a local Dex; only the local stack sets it, and
without it a project trusts only `https://` issuers. It refuses to start with a missing or invalid
setting.

```mermaid
flowchart LR
  runs["runs: tool calls, work, results"]
  governance["governance: Grants, approvals, revoking a Grant"]
  record["record: append-only entries"]
  runs -- "decide, open approval" --> governance
  governance -- "queue an approved run, fail the runs a revocation stops" --> runs
  governance -- "record approvals and revocations, are its calls done with?" --> record
  governance -- "the newest version and its uses" --> deploys
  runs -- "record how a run ended" --> record
  record -- "is this the running run's call?" --> runs
  record -- "does a Grant apply?" --> governance
  record -- "is the connector's credential live? is the provider's key live?" --> credentials
  record -- "the newest version's agent" --> deploys
  record -- "meter an answer's usage" --> metering
  metering["metering: usage"]
  tenancy["tenancy: operator, projects, providers, project admins, deploy credentials"]
  deploys["deploys: versions, builds, what waits"]
  identity["identity: people, sign-ins, sessions, acts"]
  credentials["credentials: each connector's credential and model provider's key, live or revoked"]
  vault(["vault"])
  egress(["egress"])
  deploys -- "may this credential deploy? how many project admins?" --> tenancy
  deploys -- "what was approved" --> governance
  deploys -- "is a model provider's key entered?" --> credentials
  tenancy -- "project key, sealed client secret" --> vault
  identity -- "client id, invitation, is a project admin?" --> tenancy
  identity -- "record a refused sign-in or a redemption" --> record
  identity -- "provider's endpoints and keys, code exchange" --> egress
  identity -- "approve a version's changes" --> governance
  identity -- "enter or revoke a credential or a model key" --> credentials
  credentials -- "store or delete the sealed credential" --> vault
  credentials -- "fail the runs a revocation stops, record it" --> runs
  credentials -- "the newest version's providers" --> deploys
  credentials -- "are the model calls through a key done with?" --> record
  agents["agents: sessions, events, turns"]
  agents -- "the newest version's agent and its tools" --> deploys
  agents -- "is the provider's key live?" --> credentials
  agents -- "the session's model steps, mark one uncertain" --> record
  agents -- "a tool call of a session step, its run" --> runs
  agents -- "tokens of each answer" --> metering
  agents -- "is this the operator's project?" --> tenancy
  agents -- "model calls, streamed" --> egress
  record -- "the turn's model step, queue the turn" --> agents
  runs -- "a session step's run ended" --> agents
```

Each module has `domain`, `application`, `ports` and `adapters` folders, and its `mod.rs` is its
public interface; the `layers` check keeps it so.

- **governance** owns `tool_grant` and `approval`. A Grant comes only from a project admin's
  approval of a version's changes, which is bound to the version's id and its manifest's hash, so
  an approval of a version that is no longer the newest, or of a manifest other than the one shown,
  is refused. It writes a Grant per tool and endpoint the version uses, keyed by both, with the
  values the version declares for it (the connector's host and credential kind, the endpoint's
  method, path, effect and facts), in place of the Grant of the same use. A Grant applies only while
  the project's newest version declares that use with those values, so a version that changes or
  removes them stops it when it is kept, and approving that version makes it apply again; the
  walking skeleton's fixture Grant keeps no values and applies only while the project has no
  version. A tool is called only while every endpoint it uses has a Grant that applies, and a call
  any of whose Grants is a write waits for the approval of its exact effect (the tool and its
  input), which is answered once; approving a
  version's changes writes its Grants and records the approval in one transaction. Revoking a
  Grant, which needs no new sign-in, marks it revoked by its person and records the revocation in
  one transaction that holds its connector's calls alone (a transaction-scoped advisory lock per
  project and connector, which a call being recorded holds shared), so each call is recorded wholly
  before the revocation, and counted by it, or after it, and refused; then it fails the runs
  of its tool waiting or queued. The Grant's id is the revocation's. A revocation is `pending` until every
  call recorded through it before the revocation's own entry belongs to a run that ended, or was
  recorded longer ago than three of `link`'s call time limits, 90 seconds, and is then marked
  uncertain in the record; then `confirmed`. Three, since after a call is recorded `egress` may
  still be waiting on the record's answer, then opens the credential in `vault`, and only then
  sends, each an exchange `link` ends after 30 seconds. A call recorded after the revocation, once
  the use is approved again, never moves it back to `pending`. Interface: `decide`, `open_approval`, `approve_changes`, `approved`, `called` (the
  endpoint a tool uses by its name, and where its Grant stands), `writes` (every endpoint a Grant
  of the tool approved as a write, revoked ones included), `tools_through` (the tools with a live
  Grant through a connector), `approval_of_run`, the
  route that approves an effect, and `console`'s routes of the waiting Grants, revoking one and a
  revocation's state.
- **runs** owns `run`. A run keeps its tool and input, no longer an endpoint, and may name the
  agent session and session step that started it, unique per session. Each call a running run
  makes is asked of the call route first, which answers `send` with the request for it only for
  the run's next sequence, up to 16 (`CALLS_MAX`), to an endpoint its tool uses with a Grant that
  applies and a live credential, and at most one call to an endpoint a Grant of the tool approved
  as a write, since an approval covers the tool's input and not each call's body; reads are bound
  only by the 16. Anything else is `refused` with its reason (`not_running`, `not_used`,
  `no_grant`, `credential_revoked`, `out_of_sequence`, `too_many_calls`, `second_write`). Of
  those, the route records only a refusal a revocation of the call's Grant or credential caused,
  through the record, as the record does; the record judges a request it sent again with the same
  rule. A recorded call
  counts as a write when it went where any write Grant of the tool points, so changing or revoking
  that Grant never lets a second write through. When a run ends, by its result or failed by a
  revocation, the run's session is told through `Sessions` in the same transaction, which agents'
  `SessionTurns` serves, queuing a turn that waits for it. A session step asks for its tool call
  once: asked again, it gets the run it started, with its approval. Interface: the tool-call
  routes, the work routes with the call route, `request_session_tool_call`, `session_run`,
  `session_runs`, `queue`, `running_tool`, `call_of`, `fail`, which fails the waiting and queued
  runs of the tools a revocation covers with its reason, `judge`, `holds_nul` and `Sessions`.
- **record** owns `record_entry` and `record_content`: an entry per approval, per external call
  (its content, the call's body, kept apart), per finished run, per redemption of an invitation,
  per approval of a version's changes, per credential entered, per revocation, per call a revocation
  refused and per call marked uncertain. Entries are never updated or deleted, except by the
  retention role once a year old. An entry names the run it is about; for a refused sign-in to
  `console`, the issuer and subject of the person refused; for what a project admin did, the person
  who acted; and for a revocation and each refusal it caused, the revocation. A call is recorded
  only when the runs rule lets it leave: its run is running, its tool uses the endpoint, the
  endpoint's Grant applies, its connector has a live credential, its sequence is the run's next up
  to 16, and it is not a second write; a running run's call refused because its Grant or its
  credential was revoked leaves one entry naming its run, the call's sequence and the revocation,
  whether the call route or the record refused it, and only one however often the run asks for that
  call again. The Grant, the credential and the run's calls are
  read and the entry written in one transaction that holds the connector's calls shared, so a revocation, which holds
  them alone, either ended before they are read or waits until the entry commits. A run's call
  carries the sequence its request names, unique per run, so two calls asked at once cannot both
  take one sequence, and a call recorded through a revocation is marked uncertain by its sequence. An entry about what a project
  admin did is written in the transaction of what they did (`record_act`). A model call is recorded
  before it leaves, naming its agent session, session step (`t<turn>/a<answer>/<attempt>`), agent,
  provider by its declared name and kind, and model, with its prompt's fingerprint as its content,
  only as the current model step of a running turn of its session, for the agent that turn asks, on
  the provider and model the newest version gives that agent, with a key live for the provider's
  name and kind, and once per session step; a refused one leaves a `model_call.refused` entry with
  its session and why (`not_current`, `not_newest`, `key_missing`, `key_revoked` naming the
  revocation, or `recorded`). What it checks is read and the entry written in one transaction that
  holds the provider's calls shared, as a connector's. Its outcome is recorded once, as a
  `model_call.answered` entry, its text, chosen tools and replay kept as content and its finish on
  the entry, with its usage metered in the same transaction, or a `model_call.failed` entry naming
  its code; the session's turn is queued again in that transaction too, its row locked even while
  a replica holds the turn, and a second outcome is refused and changes nothing. Sessions' turns
  come through the `Turns` port, which agents' `SessionTurns` serves, reading the turn's model
  step while it holds the session's row. A model key's revocation counts the model calls
  recorded through its name and kind before the revocation's entry: each has its outcome, or, once
  recorded longer ago than `egress` may still take on it (its time to read an answer,
  `XOR_CONDUCTOR_MODEL_CALL_TIME`, 600 seconds by default, and three of `link`'s call time
  limits), is marked `model_call.uncertain`, once, with no usage, and a late
  outcome is refused. A session's model steps are read with their outcome and its content
  (`session_model_steps`), and one older than `egress` may still take on it is marked uncertain
  (`lose_model_call`), so the next attempt asks again. Interface: `record_event`, `record_act`,
  `record_failed_runs`, `settled`, `model_calls_settled`, `record_refused_sign_in`,
  `refused_sign_ins`, `session_model_steps`, `lose_model_call`, `model_call_limit`, `ModelCallTime`,
  `Turns`, and the
  record, model-call and outcome routes.
- **metering** owns `usage`: one row per answered model call's outcome entry, meter
  (`model_tokens`) and kind of token (`input`, `output`, `cache_read`, `cache_write`,
  `reasoning`), each with a quantity above zero, from the usage the provider reported: input
  counts every token the model read, cache reads and writes inside it, and output counts reasoning
  inside it, so a kind the provider did not report, or reported as none, has no row. Rows are only
  added, in the transaction of the outcome they meter. Interface: `PgMetering`,
  `meter_model_tokens` and `model_tokens_of`, the tokens metered against some entries.
- **tenancy** owns `operator_credential`, `project`, `trusted_provider`, `invitation`,
  `project_admin` and `deploy_credential`. Every credential and invitation is a random value from PostgreSQL's
  `gen_random_uuid()`, kept only as its `sha256()`. A project is made by an operator, with the OIDC
  providers it trusts, each an `https://` issuer, or an `http://localhost` one where the operator
  set `XOR_CONDUCTOR_LOCAL_ISSUERS`, and the platform's client id there (1 to 255 printable
  characters without whitespace), set only then, and the invitation of its first project admin,
  whose path is that admin's page of `console`, `/console/<project>/invitations/<token>`; a deploy credential lets a builder deploy one project for an hour, and another operator's
  project is not found. Each provider's client secret is sealed by the operator's tool for the
  project's key and stored once: the sealing route answers the project's key, which tenancy reads
  from `vault` through its `CredentialStore` port, with a fresh random ticket kept on the
  provider's row, replacing any earlier one; the client-secret route accepts a sealed secret only
  while that provider has none stored and only with its ticket, spends the ticket whatever `vault`
  answers, passes the sealed bytes to `vault` unopened, and marks the secret stored only once
  `vault` stored it. Both routes hold the provider's row (`FOR UPDATE`) from the check until the
  ticket is issued or spent, so two requests about one secret never interleave, and a stored
  secret is never replaced, so the operator cannot lock the project admins out. A person becomes a
  project admin only by redeeming an invitation, which a redemption uses up: `project_admin` keeps
  their issuer and subject with the invitation, and conductor may only add such a row, never
  change or remove one. Interface: `install`, `deploy_allowed`, `project_admins`, `sign_in_client`
  (the client id a sign-in through a provider uses, refusing, by name, a provider whose secret is
  not stored), `trusted_issuers`, `open_invitation`, `redeem`, `is_project_admin`, `operated`
  (whether the operator made a project) and the operation routes. Its `CredentialStore` port is served by conductor's client of `vault`
  (`vault.rs`), which credentials uses too.
- **deploys** owns `version`. An upload with a deploy credential of the project adds a version that
  starts building, numbered one past the last; a credential of another project is not found, since
  it is looked up inside the path's project. `sandbox` takes the oldest building version, and
  taking it changes nothing, so a build whose process stopped is handed out again. The manifest it
  reports is read into the project format: a manifest over `sandbox`'s 262,144 bytes refuses the
  version naming that limit, even when every field is within its own, an unknown format or field
  refuses it, naming it, and so do names, hosts, paths or references outside the format's rules or
  counts over their limits. Its model providers (at most 16, each `anthropic` or `openai`), models
  (any number, each on a declared provider, its id matching `^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$`,
  its output 1 to 65,536 tokens, 8,192 by default) and agents (at most 16, each with a description of
  1 to 1,024 characters, instructions of 1 byte to 32 KiB, a declared model and at most 64 declared
  tools, each with an input schema of at most 16 KiB) are checked so too, each name unique among its
  kind. A kept manifest, with its text's hash, is measured against what the project's admins
  approved, the values of every Grant not revoked, for the changes that wait for a project admin: a
  connector that is new or whose host or credential kind changed, an endpoint that is new or whose
  method, path, effect or facts changed, and a tool that is new or uses an endpoint it did not use
  before, counting only the connectors and endpoints some tool uses, since nothing else can be
  called. What an earlier approval covers carries over, so a deploy that changes nothing approvable
  waits for no one, and what is removed waits for no one either. A version is `active` once kept;
  the newest active one is the project's, and its changes are what `console` shows waiting, with
  every text the builder deployed, such as a tool's description, as plain JSON data. A model
  provider waits for no approval, since entering its key is the project admin's consent: the deploy
  API's answer names each one the version declares with its kind and whether a key is entered for
  that name and kind, as credentials answers it. Interface: the deploy routes, `console`'s route of
  the waiting version, `newest_uses` and `newest_uses_in`, its read in another module's
  transaction, `newest_agent`, an agent of the newest version with its model, provider and the
  tools it offers, in its order, and the
  work routes for builds and for the projects with work.
- **identity** owns `person`, `sign_in`, `console_session` and `act`. A sign-in starts at one of
  the project's providers whose client secret is stored: `egress` answers the provider's
  authorization endpoint and key set, and `openidconnect`, without an HTTP client of its own, makes
  the authorization request, a code flow with PKCE (`S256`), the `openid` scope only, a state and
  a nonce. The browser gets the cookie `__Host-xor_sign_in` (`HttpOnly`, `Secure`,
  `SameSite=Lax`, `Path=/`), `<project id>.<random value>`, and the sign-in keeps only the random
  value's hash, for 10 minutes and one use. The provider's return completes the sign-in only from
  the browser holding that cookie and with its state: `egress` exchanges the code with the project's
  client secret, and the ID token must be signed with RS256 by a key of the provider's set, asked
  again once by its key id when the set does not hold it, and name the provider as issuer, the
  platform's client id as audience, the sign-in's nonce, and an expiry not yet past. Redeeming an
  invitation names the person a project admin; any other sign-in opens a session only for one, and
  anyone else is refused, with a record entry naming their issuer and subject and no person kept,
  at most 5 entries per person an hour. A session, cookie `__Host-xor_session` (`SameSite=Strict`),
  keeps the provider's ID and access tokens, which never reach the browser, never a refresh token,
  counts only in its project, lasts `XOR_CONDUCTOR_SESSION_LIFETIME`, and is deleted at sign-out,
  or, once expired, when the project's next session opens, so its tokens are not kept longer.
  An act is asked for with what it is about: approving a version's changes names the version and
  its manifest's hash, entering or revoking a credential names the connector, or the purpose
  `model` and a model provider's name and kind for its key, and entering one is
  answered with its ticket and the project's public key and its id, which `vault` makes. It is
  answered with a sign-in at the session person's issuer with `prompt=login` and `max_age=0`, and
  performed once, by the same session, only after an ID token whose `auth_time` is no older than
  the act, no later than now give or take 60 seconds of clock skew, and within 5 minutes of it: the act's row stays held while its effect is performed, by
  governance or credentials through the `Effects` port, and is marked performed only once the
  effect succeeded, so a refused effect leaves it to perform again and none is performed twice.
  Entering a credential carries exactly one sealed credential naming the act's ticket. A redemption
  names the person a project admin, keeps them as a person, and records it with them in one
  transaction. Every route of `console`, its own and the other
  modules', checks the session and the project-admin role again (`ProjectAdmin`), and every one
  that changes something the `Origin` and a JSON body (`console_admin`). Interface:
  `platform_router`, `PgIdentity`, `EgressApi`, `Console`, `Address`, `Lifetime`, `ProjectAdmin`,
  `console_admin` and `EmptyBody`.
- **credentials** owns `connector_credential`: whether a live credential is entered for each
  connector of a project, by the connector's name, so it outlives versions, who entered it and
  when, and once revoked, who revoked it, when, and when `vault` deleted it; never its bytes. An
  entry stores the sealed bytes in `vault` unopened first, where the ticket is spent, and only then
  records the credential live, in place of a live one, with the record of its entry. Revoking marks
  it revoked and records the revocation, whose id is the credential's, in one transaction, fails
  the runs waiting or queued on its connector, and has `vault` delete it; a delete `vault` cannot
  make now is asked again whenever the revocation's state is read, and a credential entered for the
  connector since replaced the revoked one in `vault` already. An entry, a revocation and a delete
  each hold the connector's calls alone, the entry from before `vault` stores the bytes until they
  are recorded live, so a delete never falls in between and deletes a new credential by its name.
  Calls through the connector wait meanwhile for `vault`'s answer, at most `link`'s call time limit,
  each holding a database connection.
  Its revocation is `confirmed` once `vault` deleted it and every call through it before the
  revocation is done with, as governance's. A declared model provider's key is entered and revoked
  the same way, by the provider's name, one live per name, holding the provider's model calls
  alone; it is sealed for the provider's kind, and bytes sealed for another kind, or none, are
  refused before `vault` is asked. Entering a key for a name whose live key is of another kind
  revokes that one in the same transaction, recorded so, `vault` replacing its bytes. A key is live
  for a model call only for the name and kind it was entered for: its state is live, revoked when
  the newest one entered for them was revoked, or missing when none ever was, as the deploy API and
  the model providers' route answer it too. Its revocation is `confirmed` once `vault` deleted it
  and every model call through it has its outcome or was marked uncertain. Interface: `enter`,
  `revoke`, `enter_model`, `revoke_model`, `revocation`, `standing`, `model_key`,
  `model_key_standing`, and `console`'s routes of each connector with where its credential stands
  and of each declared model provider with where its key stands.
- **agents** owns `session` and `session_event`. A session is opened with an agent the project's
  newest version declares, and takes no end user's identity, as tool calls do not. Each message,
  by an id the app makes, at most 32 KiB, starts a turn; its id is looked up first, so a message
  sent again gets the sequence it was first kept as, even while its turn is under way, and a new one
  then is refused. Each event is kept once by its origin, with a sequence one past the last, so a
  turn taken up again keeps nothing twice: the message, each whole answer that says something or
  ends the turn, an attempt whose shown text is dropped, each tool call once its answer is recorded,
  its wait for approval, its result, and the turn's end with its reason (`answered`,
  `too_many_answers`, `too_many_tool_calls`, `turn_too_long`, `output_limit`, `key_missing`,
  `key_revoked`, `provider_failed` with its code, `agent_gone`). A replica takes a queued turn
  with `FOR UPDATE SKIP LOCKED` under a 30-second lease it renews every 10 seconds, and every write
  names that lease, so a replica that lost it writes nothing more; a turn taken up a fourth time
  after its lease ran out ends `turn_too_long`. It listens for queued turns on `xor_turns` and looks
  every 10 seconds, at most 64 turns at once; a replica that cannot listen only looks. A turn
  fixes the tools it offers when first taken up, then asks the model through `egress` as the
  session step `t<turn>/a<answer>/<attempt>`: an attempt the record answered is read and never
  asked again; one recorded without an outcome is waited for, the turn let go until its outcome
  queues it or `egress` may no longer post one, and queued again at once when the record, read
  again once it is let go, has an outcome that came while it was held; one `egress` may no longer
  post is marked uncertain and the next attempt asks again, after `attempt_dropped` when its text
  was shown; `provider_unavailable` and `rate_limited` before any text are asked again up to 3
  times, after 1, 2 and 4 seconds or the provider's `Retry-After` up to 30; `input_too_long` once
  more with the oldest half of the earlier turns dropped; anything else ends the turn. Its text
  goes live, in
  pieces of at most 4 KiB, with `NOTIFY` on `xor_session_pieces`, naming the project, session and
  session step. The tools one answer chooses run one after another, each as the session step
  `t<turn>/a<answer>/c<choice>`, through governance's Grant and approval as any tool call, since
  only a person answers an approval through the platform API; one the turn does not offer, with
  an input that cannot run, or with no Grant gives the model an error, and an output over 64 KiB,
  or a run `sandbox` reports failed as too large to report, gives it `output_too_large`. A turn whose tool call waits for its run lets go of itself and holds
  nothing; the run's end queues it. A turn has at most 16 answers, 16 tool calls per answer, and 15
  minutes not counting its waits for runs. Each kept event is told with `NOTIFY` on
  `xor_session_events`, naming the project, session and sequence. A session's stream, as
  `text/event-stream`, sends each durable event with `id: <seq>`, from after `Last-Event-ID`, and
  its live text as `event: text` with no id and the session step; each replica listens on one
  connection, opened with its first stream, and hands each piece and kept event to the open
  streams of its session, and a stream reads from the database the events after the last it sent,
  once subscribed, so it misses none and sends none twice, and again when quiet for 15 seconds. A
  session has at most 8 streams open on a replica; one more gets `429`, and a stream that closes
  gives its place back. The trace reads the record, metering, runs and the events' tool calls,
  never content. Interface: `PgAgents`, `EgressModels`, `SessionTurns`, `serve_turns`, `Streams`,
  the platform API's session routes with the stream and the operation API's sessions and trace.

`console`'s files are served outside any module (`console.rs`): read whole at start from
`XOR_CONDUCTOR_CONSOLE_DIR`, each project's pages at `/console/<project>/` answered with its
`index.html`, and every file with `Content-Security-Policy: default-src 'none'; script-src 'self';
style-src 'self'; font-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none';
form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'; trusted-types
'none'`, `X-Frame-Options: DENY`, `Cross-Origin-Opener-Policy: same-origin`,
`X-Content-Type-Options: nosniff` and `Referrer-Policy: no-referrer`, so an invitation's token in
its page's address leaves with no request.

```mermaid
stateDiagram-v2
  [*] --> waiting: a write is asked for
  [*] --> queued: a read is asked for
  waiting --> queued: approved
  waiting --> failed: its Grant or credential revoked
  queued --> failed: its Grant or credential revoked
  queued --> running: handed out to sandbox, once
  running --> succeeded
  running --> failed
```

## Contracts

Provides the [platform API](../../contracts/external/platform.openapi.json) (tool calls and
approvals, sessions with their messages and events, and `console`'s sign-in, sessions, acts, the version that waits, the Grants, revoking
one, each connector's credential, each declared model provider's key and where a revocation
stands, every one of which checks the
session and the project-admin role again, and whose requests that change something must carry the
platform's `Origin` and a JSON body, or are answered `403` and `415`), the
[operation API](../../contracts/external/operation.openapi.json) (projects, each provider's sealed
client secret and deploy credentials, and a project's sessions with each one's trace, with the
operator's credential as a bearer token; both APIs name the project and session as `project_id`
and `session_id` where they share a path) and the
[deploy API](../../contracts/external/deploy.openapi.json) (versions, with a deploy credential), on
the same listener, the [project format](../../contracts/external/project.schema.json), the
[work](../../contracts/internal/work.openapi.json) API, the
[record before sending](../../contracts/internal/record.openapi.json) API, and the
[request](../../contracts/internal/signed-request.openapi.json) for each exact call of a run, naming
its sequence, not signed yet. The work API's call route answers `200` with the decision, `400` for a
call over its limits and `404` for a malformed id. The record API refuses, with `409` and the
reason, a call whose run is not running, whose tool does not use its endpoint, that no applying
Grant allows, whose connector has no live credential, whose sequence is not the run's next or past
16, or that is a second write; a model call that is not the current model step of a
running turn, not on the newest version's provider and model for its agent, without a live key
for the provider's name and kind, or of a session step recorded already; and a model call's second
outcome. An outcome is at most 2 MiB.
The module `api` builds the first five documents, and the project format's schema from the
`deploys` domain's types with schemars, from the routes' own declarations
(utoipa and utoipa-axum): each handler declares its path, parameters, body and the statuses it
answers, so a route and its document cannot differ. Two kinds of answer are not declared: a
store failure answers `500`, and axum itself answers a malformed, oversized or non-JSON body with
`400`, `413`, `415` or `422`. `api`'s tests fail when a document
differs byte for byte from its committed file, and call every operation through the served routes,
at least once per declared status, failing on an answer the document does not declare; those that
need the store end in `_in_postgres`, and those of each provider's client secret run against a
fake of `vault` served on 127.0.0.1. The platform API's wire types are its own, and its response
types accept fields they do not know, so adding one is not a breaking change; the internal
contracts' come from `crates/protocol`.

Consumes the [credential](../../contracts/internal/credential.openapi.json) API of `vault`, with
its service key as a bearer token: a project's key, storing a provider's client secret or a
connector's credential in the [sealed credential](../../contracts/external/sealed.schema.json)
format, its issuer or connector percent-encoded as one path segment, storing a model provider's key
as the purpose `model`, sealed for its kind, and deleting a connector's credential or a model key
once revoked; it never asks `vault` for a credential. `vault`'s refusals become the
operation and platform APIs' own answers: not of the format `400`, a spent ticket `409`, over 4 KiB
`413`, not opening `422`, and anything else, a wrong key included, `502`.

Consumes the [outbound requests](../../contracts/internal/outbound.openapi.json) API of `egress`:
a provider's authorization endpoint and key set, asked again with a key id it did not hold, and the
exchange of a sign-in's code, which `egress` makes with the client secret it opens from `vault`.

## Data

A project, its versions, and the people who govern it with what they enter:

```mermaid
erDiagram
  OPERATOR_CREDENTIAL ||--o{ PROJECT : "makes"
  PROJECT ||--|{ TRUSTED_PROVIDER : "trusts"
  PROJECT ||--o{ INVITATION : "invites"
  PROJECT ||--o{ DEPLOY_CREDENTIAL : "lets deploy"
  PROJECT ||--o{ VERSION : "deploys"
  INVITATION ||--o| PROJECT_ADMIN : "names, once"
  PROJECT ||--o{ PERSON : "knows"
  PROJECT ||--o{ SIGN_IN : "starts"
  PERSON ||--o{ CONSOLE_SESSION : "signs in"
  CONSOLE_SESSION ||--o{ ACT : "asks"
  PERSON ||--o{ CONNECTOR_CREDENTIAL : "enters, revokes"
  PROJECT ||--o{ CONNECTOR_CREDENTIAL : "holds, one live per purpose and name"
```

- **operator_credential:** the hash of the operator's credential; no project can read it.
- **project, trusted_provider, invitation, deploy_credential:** a project; each OIDC issuer it
  trusts with the platform's client id there, the ticket issued to seal its client secret and
  whether `vault` stores that secret (a provider trusted before client ids were kept has none);
  the hash of its first project admin's invitation; and the hash of each deploy credential with
  when it expires. `xor_conductor` may update only a provider's ticket and stored mark.
- **version:** a version's number, state (`building`, `active`, `refused`), bundle, then the
  manifest its build read with that text's `sha256()`, or the refusal, and the changes that waited
  when it was kept.
- **project_admin:** the issuer and subject of the person an invitation named a project admin.
  `xor_conductor` may only read and add rows.
- **person:** a person a project knows, by issuer and subject together, so one subject at two
  providers is two people; kept only once they are a project admin.
- **sign_in:** a sign-in under way: the hash of its cookie's random value, the provider, its state,
  nonce and PKCE verifier, what it is for (`redeem`, `sign_in` or `reauthenticate`) with the
  invitation, or the session and act, it is for, its expiry 10 minutes on, and when it was used.
- **console_session:** the hash of its cookie's random value, its person, the provider's ID and
  access tokens, and its expiry; deleted at sign-out.
- **act:** an act asked in a session: its kind, what it is about (the version and manifest hash it
  approves, the connector whose credential it enters or revokes, or the model provider's name and
  kind whose key it enters or revokes), its ticket when it enters a
  credential, when it was asked, the `auth_time` of the sign-in made for it, and when it was
  performed.
- **connector_credential:** a connector's credential or a model provider's key, never its bytes:
  its purpose (`connector` or `model`), the connector's or provider's name, a model key's kind
  (`anthropic` or `openai`), who entered it and when (no one for the walking skeleton's fixture),
  and once revoked, who revoked it, when, and when `vault` deleted it. At most one is live per
  purpose and name. `xor_conductor` may add
  one, and only mark one revoked or deleted.

What runs, what is recorded and metered, and the agents' sessions:

```mermaid
erDiagram
  VERSION ||--o{ TOOL_GRANT : "approved"
  PERSON ||--o{ TOOL_GRANT : "approves, revokes"
  PERSON ||--o{ RECORD_ENTRY : "acts"
  TOOL_GRANT ||--o{ RUN : "allows"
  RUN ||--o| APPROVAL : "waits on"
  RUN ||--o{ RECORD_ENTRY : "leaves"
  RECORD_ENTRY |o--o| RECORD_CONTENT : "points to"
  RECORD_ENTRY ||--o{ USAGE : "meters"
  SESSION ||--o{ SESSION_EVENT : "keeps"
  SESSION |o--o{ RUN : "starts, one per session step"
  SESSION |o--o{ RECORD_ENTRY : "records its model calls"
```

- **tool_grant:** a Grant: its id, a tool of a project, its endpoint, `read` or `write`, and,
  once approved, the version and manifest hash approved, the connector's host and credential kind
  and the endpoint's facts, who approved it and when; once revoked, who revoked it and when. A
  revoked Grant is kept, and at most one Grant not revoked names a tool's endpoint.
  `xor_conductor` may add Grants, replace an approved one's values, and mark one revoked.
- **run:** a tool call: its tool, its input, its state, its output, its start-up time in
  `sandbox`, and the agent session and session step that started it, if one did, unique per
  session; the endpoint columns of earlier runs stay, and new runs leave them empty.
- **approval:** the exact effect a write waits on, `pending` or `approved`.
- **record_entry, record_content:** what happened, and its content apart. An entry names its run,
  the person who acted, and the revocation it is about or that caused it, when it has them; a run's
  call its sequence, unique per run, and a call a revocation refused unique per run, revocation
  and sequence; and a model call's entries its agent session, session step,
  agent, provider, provider kind and model, a model call unique per session step and its outcome
  (answered, failed or uncertain) too, an answer its finish. `xor_conductor` cannot
  change or delete either; it may only run `erase_record_content`, which deletes one entry's content
  for a privacy erasure, a function no code calls yet.
- **usage:** what an answered model call consumed: its outcome entry, meter, kind and quantity,
  above zero, unique per entry, meter and kind, kept apart from the record, whose retention may
  delete its entries. `xor_conductor` may only read and add rows.
- **session, session_event:** a session's agent, state (`idle`, `working`, `waiting`), latest
  sequence and latest turn: its number, the tools it offers, the model step it asks and whether
  its text was shown, the step whose run ended, its lease, whether it is held and until when, how
  often it was abandoned, when it began and how long it waited for runs; and each event with its
  sequence, turn, kind, body and origin, unique per session. `xor_conductor` may only read and add
  events.

`projects_with_work()` answers which projects have a queued run or a building version, so `sandbox`
starts a process for each, and `projects_with_turns()` which have a working turn, so a replica
looks for one to take up. They read across every project, so they run with the rights of
`xor_work`, a role that may log in nowhere and reads only `project_id` and `state` of the rows with
work through policies of its own; only `xor_conductor` may call them, and they answer only ids.
Each is called in a transaction set to the nil uuid, which no project has
(`database::projects_answered`): a pooled connection otherwise keeps an empty project setting from
its last project's transaction, which the projects' isolation policies cannot read as a uuid.

Every table but `operator_credential` has `project_id` with forced row-level security;
`operator_credential` is a restricted table that only `xor_conductor` reads, through its own
policy. `catalog.json` names the roles and the work functions the `catalog` check judges, and
`database/roles.sql` creates the roles.

## Sensitive zones

Approvals, the action record and organization isolation, whose attack lists are
`security/approvals.md`, `security/action-record.md` and `security/organization-isolation.md` in
the system's direction repository: a deploy credential is checked inside its project, so one of
another project is not found, and a provider's stored client secret is never replaced, so an
operator cannot lock a project's admins out
(`an_operator_replacing_a_stored_client_secret_is_refused_in_postgres`). Identity, whose list is
`security/identity.md`: each attack on a sign-in, an ID token, a session or an act has a test named
as the attack in `src/identity/tests/`, against PostgreSQL and a fake of `egress` that signs ID
tokens with an RSA key made at test time. Approvals, credentials and the action record's attacks
on what a project admin governs have tests named as the attack in `src/governance/tests.rs`,
`src/credentials/tests.rs` and `src/identity/tests/`, against a fake of `vault` that keeps its
credential contract: a credential entered never appears in clear in an answer, a table or a log,
since conductor passes it to `vault` unopened and never asks for it back; a revoked Grant or
credential lets no call be recorded and fails the runs waiting or queued on it; and an approval
of a version no longer the newest is refused. The agent loop's attacks have tests named as what
they defend in `src/agents/tests/attacks.rs`: neither the model nor a tool answers an approval, a
tool result telling the model to write still leaves the write waiting for approval, each stop of a
turn names its reason, a turn taken up again meters each answer once, and a model call the record
refuses leaves an entry with its session. Metering, whose list is `security/metering.md`: a model
call's tokens are counted once, as the kinds the provider reported, only for its own project, and
match the record with no difference, by
`usage_is_unique_per_entry_meter_and_kind_and_matches_the_record_in_postgres`,
`each_providers_usage_is_metered_as_the_kinds_it_reported_in_postgres`,
`a_second_outcome_of_a_model_call_is_refused_and_changes_no_usage_in_postgres`,
`usage_is_counted_only_for_the_project_whose_call_it_was_in_postgres` and
`an_uncertain_model_call_is_metered_with_no_tokens_and_a_late_outcome_is_refused_in_postgres` in
`src/record/tests/model_calls.rs`, and, across a turn taken up again and for each stop of a turn,
by `a_turn_taken_up_again_meters_each_answer_once_in_postgres`,
`each_stop_of_a_turn_names_its_reason_in_postgres` and
`each_stop_of_a_turn_before_the_model_is_asked_names_its_reason_in_postgres` in
`src/agents/tests/attacks.rs`. Rejection and expiry, the hash chain and its seal are
not built yet, and the platform API still takes tool calls and approvals without a session.

## Use cases

Requesting a tool call, the route of the platform API:

```mermaid
sequenceDiagram
  participant H as runs http adapter
  participant A as runs application
  participant G as governance
  participant S as PgRuns
  H->>A: request_tool_call(project, tool, input)
  A->>G: decide: the tool's Grant
  A->>S: create the run, waiting for a write, queued for a read
  opt a write
    A->>G: open the approval of its exact effect
  end
  H-->>H: 202 with the run, or 400 and 404
```

Handing out work, for `sandbox`:

```mermaid
sequenceDiagram
  participant H as runs http adapter
  participant A as runs application
  participant S as PgRuns
  H->>A: hand_out_work(project)
  A->>S: claim the oldest queued run, marking it running
  H-->>H: 200 with the run, its tool and its input, 204, or 404 for a malformed project
```

Approving a write, the route of the platform API:

```mermaid
sequenceDiagram
  participant H as governance http adapter
  participant A as governance application
  participant G as PgGovernance
  participant R as record
  participant Q as runs
  H->>A: approve(project, approval)
  A->>G: approval's run and state
  A->>G: mark approved, only if pending
  A->>R: record approval.approved
  A->>Q: queue the run, waiting to queued
  H-->>H: 200, or 404 and 409
```

Deciding a call a run asks for, for `sandbox`:

```mermaid
sequenceDiagram
  participant H as runs http adapter
  participant A as runs application
  participant S as PgRuns
  participant C as record and governance
  H->>A: ask_call(project, run, sequence, endpoint)
  A->>S: the run's tool while running
  alt not running
    H-->>H: 200, refused not_running
  else running
    A->>C: the endpoint its tool uses by that name, its Grant, the credential, the tool's writes, the run's calls
    alt not used
      H-->>H: 200, refused not_used
    else its Grant or credential revoked
      A->>C: call.refused entry naming the run and the revocation, once
      H-->>H: 200, refused no_grant or credential_revoked
    else judged
      H-->>H: 200, send with the request for that sequence, or refused with why
    end
  end
```

Recording a call before it leaves, for `egress`:

```mermaid
sequenceDiagram
  participant H as record http adapter
  participant A as record application
  participant Q as runs
  participant G as governance and credentials
  participant S as PgRecord
  H->>A: record_call(request, sequence, body)
  A->>Q: tool of the run while running
  alt not running
    A-->>H: refused, 409
  else running
    A->>S: begin a transaction holding the connector's calls shared
    A->>G: in it: the endpoint its tool uses, its Grant, the credential, the tool's writes
    A->>S: in it: the run's calls recorded so far
    alt not the endpoint the tool uses by that name
      A-->>H: refused, 409
    else its Grant or credential revoked
      A->>S: call.refused entry naming the run and the revocation, once
      A-->>H: refused, 409
    else not the next sequence, past 16, or a second write
      A-->>H: refused, 409
    else it may leave
      A->>S: content and external_call entry with its sequence, in the held transaction
      A-->>H: 201 with the entry's id
    end
  end
```

Approving a version's changes, an act `console` asks for and performs after a new sign-in:

```mermaid
sequenceDiagram
  participant H as identity acts adapter
  participant I as identity application
  participant G as governance application
  participant S as PgGovernance
  participant D as deploys
  participant R as record
  H->>I: perform(session, act, payload)
  I->>I: hold the act: same session, not performed, fresh auth_time, its payload
  I->>G: approve_changes(project, person, version, manifest hash)
  G->>D: the newest version, its hash and uses
  alt another version or hash
    G-->>H: refused, 409, the act left to perform
  else the newest
    G->>S: a Grant per tool and endpoint, with the version's values
    G->>R: record changes.approved with the person, in the same transaction
    I->>I: mark the act performed
    H-->>H: 200
  end
```

Entering a connector's credential, after the act was asked for and answered with its ticket and
the project's public key:

```mermaid
sequenceDiagram
  participant B as console
  participant H as identity acts adapter
  participant C as credentials application
  participant V as vault
  participant S as PgCredentials
  participant R as record
  B->>B: seal the credential for the project's key, naming the act's ticket
  B->>H: perform(act, sealed)
  H->>C: enter(project, person, connector, sealed)
  C->>S: hold the connector's calls alone, until the credential is live
  C->>V: PUT the sealed bytes, unopened, spending the ticket
  alt vault refuses
    C-->>H: 400, 409, 413, 422 or 502, nothing kept
  else stored
    C->>S: the connector's credential live, in place of a live one
    C->>R: record credential.entered with the person, in the same transaction
    H-->>H: 200
  end
```

Revoking a Grant or a credential, and reading where the revocation stands:

```mermaid
sequenceDiagram
  participant H as console routes
  participant A as governance or credentials application
  participant S as store
  participant Q as runs
  participant R as record
  participant V as vault
  H->>A: revoke(project, person, Grant or connector)
  A->>S: hold its connector's calls alone and mark it revoked by the person
  A->>R: record the revocation, in the same transaction
  A->>Q: fail the waiting and queued runs it covers, with the reason
  A->>R: record each failed run with the revocation
  opt a credential
    A->>V: DELETE the credential, holding the connector alone, asked again later if it fails
  end
  H-->>H: 200 with the revocation, pending
  H->>A: revocation(project, id)
  A->>R: every call through it before its entry: its run ended, or older than 90 seconds?
  A->>R: mark each older call of a run still going uncertain, once
  H-->>H: 200, confirmed once vault deleted it and no call is pending
```

Completing a sign-in, the provider's return to the platform API's callback:

```mermaid
sequenceDiagram
  participant H as identity http adapter
  participant A as identity application
  participant S as PgIdentity
  participant E as egress
  participant T as tenancy
  participant R as record
  H->>A: callback(sign-in cookie, state, code)
  A->>S: use the cookie's sign-in with that state, once, unexpired
  A->>T: the provider's client id
  A->>E: exchange the code with the verifier
  A->>E: the provider's key set, again by key id if needed
  A->>A: verify the ID token: RS256, issuer, audience, expiry, nonce
  alt an act's sign-in
    A->>S: auth_time no older than the act, same person and session
    H-->>H: 303 to /console/<project>/?act=<id>
  else an invitation redeemed, or a project admin
    A->>T: redeem the invitation, or is a project admin?
    A->>S: the person, and a new session
    H-->>H: 303 to /console/<project>/ with __Host-xor_session
  else anyone else
    A->>R: record sign_in.refused with issuer and subject, at most 5 an hour
    H-->>H: 303 to /console/<project>/?refused=not-admin
  end
```

Storing a provider's client secret, the operation API's route, after the sealing route issued its
ticket:

```mermaid
sequenceDiagram
  participant H as tenancy http adapter
  participant A as tenancy application
  participant S as PgTenancy
  participant V as vault
  H->>A: store_client_secret(operator, project, issuer, sealed)
  A->>S: the operator made the project?
  A->>S: hold the provider's row, its ticket and stored mark
  alt untrusted, stored, or another ticket
    A-->>H: refused, 404 or 409, nothing changed
  else its ticket, nothing stored
    A->>V: PUT the sealed bytes, unopened
    A->>S: spend the ticket, mark stored only if vault stored it
    A-->>H: 201, or vault's refusal as 400, 409, 413, 422 or 502
  end
```
