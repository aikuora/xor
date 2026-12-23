# conductor

The decider: it governs tool calls, hands each approved run to `sandbox` once, and records every
external call before `egress` sends it. It also makes the operator's projects with the OIDC
providers they trust, passes each provider's client secret, sealed by the operator's tool, to
`vault` unopened, makes the credentials that let a builder deploy a project, keeps each version a
builder deploys with the manifest its build read, and answers what waits for a project admin. It
signs a project's admins in to `console` at the project's OIDC providers, through `egress`, keeps
their sessions, and serves `console`'s files; a governance client the installer registers signs
them in the same way for a short-lived governance token. A project admin governs there: they approve a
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
serves the platform, governance, operation, events and deploy APIs (`XOR_CONDUCTOR_PLATFORM_ADDRESS`,
`0.0.0.0:8080` by default) and
the internal APIs for the platform's own units (`XOR_CONDUCTOR_INTERNAL_ADDRESS`, `0.0.0.0:8081`),
the internal listener alone over TLS 1.3 with `link`'s listener, with the certificate and key in
the files `XOR_CONDUCTOR_TLS_CERT_FILE` and `XOR_CONDUCTOR_TLS_KEY_FILE`, read once at start,
connected as the application role (`XOR_CONDUCTOR_DATABASE_URL`), which owns nothing and cannot
bypass row-level security. Every database URL, `conductor migrate`'s
(`XOR_CONDUCTOR_MIGRATION_DATABASE_URL`) and `conductor install`'s too, names
`sslmode=verify-full` and the authority as `sslrootcert` unless its host is on the loopback, so
conductor reaches PostgreSQL only over TLS, verifying its certificate for its name. Each query runs in a transaction that sets `xor.project_id`, so it sees
only its project's rows. What a project admin does and its record entry commit together: the
module that does it begins one transaction (`Work`), each module writes its own rows in it through
its ports, and it commits once, so neither is ever kept without the other. It reaches `vault` at `XOR_CONDUCTOR_VAULT_URL` with its service key, read
from the file `XOR_CONDUCTOR_VAULT_KEY_FILE` (a Compose secret), never from the environment
itself, and `egress`'s outbound requests API at `XOR_CONDUCTOR_EGRESS_URL`, its only way to the
OIDC providers and the model providers, with the key of its pair with `egress`, read from the file
`XOR_CONDUCTOR_EGRESS_KEY_FILE`. Both are `https` URLs (`http` only on the loopback, where the
tests' fakes listen), reached with `link`'s internal client trusting only the installation's
authority, whose certificate is in the file `XOR_CONDUCTOR_CA_FILE`; one client per unit is built
at start and shared by every adapter that reaches it. Each internal route answers only its own
caller, each known by the key of its pair with conductor: the list of projects with work only
`sandbox`'s main process, with `sandbox`'s key, from the file `XOR_CONDUCTOR_SANDBOX_KEY_FILE`;
each project's routes only that project's process, with the project's own key; and the record
routes only `egress`, with the key from the file `XOR_CONDUCTOR_RECORD_KEY_FILE`.
`XOR_CONDUCTOR_PUBLIC_URL` is the platform's origin as a browser reaches it, https,
or http only on `localhost`, `127.0.0.1` or `[::1]`, since a browser keeps `__Host-` cookies only
from a secure origin; the provider sends the browser back to its `/v1/sign-in/callback`, and every
console request that changes something must come from it. `XOR_CONDUCTOR_SESSION_LIFETIME` is how
long a console session lasts, such as `90s`, `30m` or `12h`, positive and at most `12h`, the
default. `XOR_CONDUCTOR_TOKEN_KEYS_FILE` is the file of the keys platform tokens are signed with
(a Compose secret): one or two lines, each an Ed25519 private key in PKCS#8, in base64; the first
signs, and each checks and is published, so a key rotates in three deploys: added second, moved
first, then removed once a token lifetime has passed. `XOR_CONDUCTOR_REQUEST_KEYS_FILE` is the
file of the keys `conductor` signs each connector call's, model call's and code exchange's request
with, in the same form: a compact JWS of type `request+jwt`, EdDSA, naming its key by its RFC 7638
thumbprint, valid for 120 seconds. Its first key signs and each checks the requests the record
routes take again; it rotates in three deploys too: the new public key is added to `egress` and
`vault`, the new key then signs first here, and the old one leaves all three once 150 seconds,
a request's lifetime and its leeway, have passed. `XOR_CONDUCTOR_TOKEN_LIFETIME` is how long a
platform token lasts, positive and at most `1h`, `15m` by default.
`XOR_CONDUCTOR_GOVERNANCE_CLIENTS` lists the governance clients, which only the installer
registers, as JSON: `[{"id": "xor-cli", "redirect_uris": ["http://127.0.0.1/callback"]}, {"id":
"admin-web", "redirect_uris": ["https://admin.acme.example/signed-in"], "origins":
["https://admin.acme.example"]}]`. Each id is 1 to 64 of `a-z`, `0-9` and `-`, listed once; each
client has a redirect address, https, or http on `127.0.0.1` or `[::1]`, which then matches on any
port, never with a fragment; each origin a browser client calls from is an https origin, or an http
one on this machine. Anything else refuses to start; unset, no client is registered.
`XOR_CONDUCTOR_GOVERNANCE_TOKEN_LIFETIME` is how long a governance token lasts, positive and at
most `1h`, `15m` by default. `XOR_CONDUCTOR_APPROVAL_LIFETIME`
is how long the approval of a write's step waits for the person who asked, positive and at most
`168h`, `24h` by default; a sweep every minute, and every read or answer of it, expires it once
past that. `XOR_CONDUCTOR_EVENTS_RETENTION` is how long the event feed keeps an event after it is
fed, such as `30d` or `36h`, at least `1d`, `30d` by default. `XOR_CONDUCTOR_MODEL_CALL_TIME`
is how long `egress` reads a model's answer, as
`egress`'s own `XOR_EGRESS_MODEL_CALL_TIME` sets it, which it must equal: positive and at most
`600s`, the default; `conductor` takes a model call recorded longer ago than that and three of
`link`'s call time limits for lost. Only a test that waits for a lost call shortens it. `XOR_CONDUCTOR_CONSOLE_DIR` is the folder of `console`'s build, read whole at start and
served under `/console/`; without it no console is served. `XOR_CONDUCTOR_LOCAL_ISSUERS=true` lets a
project trust an `http://localhost` issuer, such as a local Dex; only the local stack sets it, and
without it a project trusts only `https://` issuers. `XOR_CONDUCTOR_TEAM_ISSUER` is the team issuer,
which signs in the builder's team, as JSON with exactly `issuer` and the engine's `client_id` there
and no secret: `{"issuer": "https://id.acme.example", "client_id": "xor"}`, the issuer under the
same rules as a project's; unset, the engine has none and makes no team project.
`XOR_CONDUCTOR_ENGINE_KEY_FILE` is the file of the engine's own key (a Compose secret), apart from
the token and request keys and never rotated with them: exactly one line, an Ed25519 private key in
PKCS#8, in base64, which `tools/keys` makes; it signs the client assertions a sign-in at the team
issuer authenticates with, and the operation API answers its public half. It refuses to start with
a missing or invalid setting.

```mermaid
flowchart LR
  runs["runs: tool calls, work, results"]
  governance["governance: Grants, approvals, revoking a Grant"]
  record["record: append-only entries"]
  runs -- "decide, open a step's approval, cancel those of the runs a revocation fails" --> governance
  runs -- "the SHA-256 of a version's component" --> deploys
  governance -- "let an approved step leave, queue its run, end one rejected or expired, fail the runs a revocation stops, whose run is it?" --> runs
  governance -- "record approvals opened, answers, expiries, refusals, revocations and approved changes, are its calls done with?" --> record
  governance -- "the newest version, its uses and a tool's description" --> deploys
  governance -- "show an approval in its tree, the tree it was shown in" --> trees
  trees["trees: interface trees"]
  runs -- "record a run's first start and how each attempt ended, a refused tool call" --> record
  record -- "is this the running run's step? mark it sent, answered or uncertain" --> runs
  runs -- "the answer saved for a step" --> record
  record -- "does a Grant apply? who approved the step?" --> governance
  record -- "is the connector's credential live? is the provider's key live?" --> credentials
  record -- "the newest version's agent" --> deploys
  record -- "meter an answer's tokens, an execution, an attempt's compute" --> metering
  record -- "whose run is it?" --> runs
  metering["metering: usage"]
  metering -- "is this the operator's project?" --> tenancy
  tenancy["tenancy: operator, projects, providers, apps, project admins, deploy credentials"]
  deploys["deploys: versions, builds, what waits"]
  identity["identity: people, sign-ins, sessions, governance tokens, acts, platform tokens"]
  credentials["credentials: each connector's credential and model provider's key, live or revoked"]
  vault(["vault"])
  egress(["egress"])
  deploys -- "may this credential deploy? how many project admins?" --> tenancy
  deploys -- "record a version deployed, built or refused" --> record
  tenancy -- "record a project or a deploy credential made" --> record
  deploys -- "what was approved" --> governance
  deploys -- "is a model provider's key entered?" --> credentials
  tenancy -- "project key, sealed client secret" --> vault
  identity -- "client id, invitation, is a project admin? an app's secret, add or remove an app" --> tenancy
  identity -- "record a refused sign-in, a redemption, an app added or removed" --> record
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
  agents -- "the session's model steps, mark one uncertain, record a refused request" --> record
  agents -- "a tool call of a session step, its run" --> runs
  agents -- "tokens of each answer" --> metering
  agents -- "is this the operator's project?" --> tenancy
  agents -- "model calls, streamed" --> egress
  agents -- "the person a platform token names, does it still count?" --> identity
  runs -- "the person a platform token names" --> identity
  governance -- "the person a platform token names" --> identity
  record -- "the turn's model step, the session's person, queue the turn" --> agents
  runs -- "a session step's run waits, with its tree, or ended" --> agents
  events["events: the feed"]
  events -- "the entries after a seq, without content" --> record
  events -- "each entry's usage" --> metering
  events -- "each run's tool, each step's endpoint" --> runs
  events -- "each step's approval" --> governance
  events -- "the project's operator, the credential's operator, is this the operator's project?" --> tenancy
```

Each module has `domain`, `application`, `ports` and `adapters` folders, but `callers`, which has
no I/O to port and only `domain` and `adapters`, and its `mod.rs` is its public interface; the
`layers` check keeps it so.

- **governance** owns `tool_grant`, `approval`, `project_review` and `changes_review`. A Grant comes only from a project admin's
  approval of a version's changes, which is bound to the version's id and its manifest's hash, so
  an approval of a version that is no longer the newest, or of a manifest other than the one shown,
  is refused. It writes a Grant per tool and endpoint the version uses, keyed by both, with the
  values the version declares for it (the connector's host and credential kind, the endpoint's
  method, path, effect and facts), in place of the Grant of the same use. A Grant applies only while
  the project's newest version declares that use with those values, so a version that changes or
  removes them stops it when it is kept, and approving that version makes it apply again; a Grant
  kept with no values, as only tests keep one, applies only while the project has no version. A tool is called only while every endpoint it uses has a Grant that applies, and each
  call its run makes to an endpoint whose Grant is a write waits for the approval of that call's
  exact effect (the tool, the connector, endpoint, method and path, and the call's facts in
  canonical form), opened for its step with the person its run acts for, the person who asked, who
  alone answers it, and its expiry, `XOR_CONDUCTOR_APPROVAL_LIFETIME` on, and shown in its first
  interface tree, which trees builds from the newest version's declaration of the call, its facts
  and the tool's description. It is `pending`, then `approved` or `rejected` by an action node of
  that tree, naming the tree's version, `expired` past its lifetime, or `cancelled` when a
  revocation fails its run. It is read, with its tree, and answered only through the end user's
  platform token: to anyone else there is no such approval (`404`). A read or an answer first
  checks that token, holding its app and person, then holds the run's row and then the approval's,
  checks the person, the state, the expiry and the version, takes the
  node's action from conductor's own copy of the tree, marks the approval with who answered with
  which node of which version, lets the step leave, queueing the run if its attempt already ended
  waiting, or ends the step and the run as `rejected`, and records the answer with the person who
  asked and the node, in one transaction; an answer to an approval answered, expired or cancelled,
  naming another version, or a node that is no action of the tree is refused (`409`), so of
  concurrent answers exactly one counts. A read or an answer of an approval past its lifetime
  expires it first, and a sweep every minute expires the others, each in a transaction that holds
  the run's row and then the approval's, as an answer does: the run ends as `expired`, and the
  expiry is recorded. Each refused read or answer is recorded with the token's person, within the
  record's cap. Approving a version's changes writes its Grants and records the approval in one
  transaction. A project's review setting (`project_review`, one row made the first time it is set;
  a project without one does not require a review) is read through the governance API and set only
  as the act `set_review`, recorded as `review.changed` with its person and value; turning it on
  while the project has fewer than two project admins is refused (`409`, `review.too_few_admins`).
  While it is on, approving a version's changes is judged in its transaction, which holds the
  project's review alone (a transaction-scoped advisory lock per project, which changing the
  setting holds too) and reads the newest version there: the person who deployed the version is
  refused (`403`, `review.deployer`); the first approval of a version whose deploy named no one is
  kept as its review (`changes_review`, one per version and manifest hash), recorded as
  `changes.reviewed`, and passes nothing, so its changes keep waiting and the act answers that one
  more approval is needed; the same project admin's second approval is refused (`409`,
  `review.same_person`); and another project admin's approval passes them as when it is off. A
  newer version needs reviews of its own, since approving an older one is refused as outdated.
  Each refusal is recorded with its person, within the record's cap. Revoking a
  Grant, which needs no new sign-in, marks it revoked by its person and records the revocation in
  one transaction that holds its connector's calls alone (a transaction-scoped advisory lock per
  project and connector, which a call being recorded holds shared), so each call is recorded wholly
  before the revocation, and counted by it, or after it, and refused; then it fails the runs
  of its tool waiting or queued, cancelling their approvals. The Grant's id is the revocation's. A revocation is `pending` until every
  call recorded through it before the revocation's own entry belongs to a run that ended, or was
  recorded longer ago than three of `link`'s call time limits, 90 seconds, and is then marked
  uncertain in the record; then `confirmed`. Three, since after a call is recorded `egress` may
  still be waiting on the record's answer, then opens the credential in `vault`, and only then
  sends, each an exchange `link` ends after 30 seconds. A call recorded after the revocation, once
  the use is approved again, never moves it back to `pending`. Interface: `decide`,
  `open_approval` (of a step's effect, shown in its tree), `cancel_approvals`, `approval_answer`
  (who approved a step with which node), `ApprovalLifetime`, `serve_expiry` (the sweep),
  `approve_changes`, `set_review`, `version_review` (what approving a version's changes still
  needs), `approved`, `called` (the endpoint a tool uses by its name, whether it reads or
  writes, the fields it declares in the body, and where its Grant stands), `tools_through` (the
  tools with a live Grant through a connector), the routes that read and answer an approval, and
  the governance API's routes of the Grants, revoking one, a revocation's state and the review
  setting.
- **trees** owns `interface_tree`: the tree an approval is shown in, `{id, version, root}`, built
  once from the call's declaration, its facts and the builder's texts, with version 1, and never
  changed; another version would be another row, and only the newest answers. Its root is the
  `effect` node (the tool, the connector, the host, the method, the path and whether it writes),
  whose children are the tool's description as a `text` node, when it has one, each fact as a
  `fact` node (its name, where it travels and its value as JSON, the very canonical text the record
  route checks and `egress` sends), and the `approve` and `reject` `action` nodes. Every node has an
  id and one of those four kinds, and no field another kind has, so nothing in a tree is markup.
  A tree is kept as the JSON text it was shown as, never as `jsonb`, so a fact's number comes back
  as it leaves, with the session that showed it, if one did. The types are the tree's schema: the
  platform API's tree schemas come from them through schemars, converted for utoipa with no
  keyword lost, which a test checks. Neither the model nor a tool writes a tree; only governance
  shows one, as it opens an approval. Interface: `InterfaceTree`, `PgTrees`, `show_tree`,
  `newest_tree`, `Shown`, `shown_facts`, `Travel` and `Action`.
- **runs** owns `run` and `step`. A run keeps its tool and input, no longer an endpoint, its version, the
  project's newest active version when its tool call was asked for, the one governance decided it
  by, the person it acts for, the end user whose platform token asked for it or the person of the
  session whose step did, who alone reads it, and may name the agent session and session step that
  started it, unique per session. A run is
  handed out with its version and the SHA-256 of the component that version's build kept, which
  deploys answers through `Components`, so it runs that component however many versions follow;
  none for a project with no version. The SHA-256 is read in the transaction that marks the run
  running and records its start, so a run it cannot be read for stays queued and counts nothing. A run is queued at once, a write's included. Each
  call a running run makes is asked of the call route first, as a step of the run (`step`), saved
  the first time the run asks for it with its sequence, endpoint and facts in canonical form: the
  body's fields its endpoint declares, keys sorted, no whitespace, each number in its shortest form,
  so a body with a field it does not declare, a key given twice, a number spelled otherwise or an
  integer beyond 2^53 - 1 in magnitude is refused (`400`) before any step is saved. The run's row is held while its step at that sequence
  is read and saved, so two calls of one sequence never both pass. A new call is saved only as the
  run's next sequence, up to 16 (`CALLS_MAX`), to an endpoint its tool uses with a Grant that
  applies and a live credential: a read is answered `send` with the request `conductor` signs
  for its step, naming its sequence and its endpoint, never its facts; a write `wait`, with the approval of its exact effect opened for its step, which only the person
  the run acts for answers, and the session whose step started the run keeps `tool_waiting` for it
  once, with the tree it is shown in, in the same transaction. A call after a step that waits is
  answered `wait` and not saved. The attempt ends at `wait`, and `sandbox` reports the run
  `waiting`; whichever comes second of the answer and that report queues the run again, or ends it
  as `rejected` or `expired`, with an output saying nothing was sent, each holding the run's row,
  so it is queued and handed out once, or ends once, its session told in the same transaction. The run runs again from its start, with the same input and its version's
  component, acting for its person with no token: each answered step is given back as `replay`
  with its saved answer, and nothing leaves; the approved step is sent, judged again on its Grant
  and credential, so a revocation since the approval refuses it; a call that differs from the step
  at its sequence is refused `diverged`, and the run ends `diverged` with no new effect; and a step
  sent with no answer known is refused `uncertain`, never sent again, and the run fails. Anything
  else is `refused` with its reason (`not_running`, `not_used`, `no_grant`, `credential_revoked`,
  `out_of_sequence`, `too_many_calls`). The route records each refusal through the record, as the
  record does: one a revocation of the call's Grant or credential caused naming the revocation, and
  any other, a call over its limits (`400`) or whose body is not its facts among them, with the
  person the run acts for, within the record's cap. The record judges a request it sent again with
  the same rule. Each attempt adds its time in `sandbox` to the run's.
  When a run ends, by its result or failed by a revocation, the run's session is told through
  `Sessions` in the same transaction, which agents' `SessionTurns` serves, queuing a turn that waits
  for it. A session step asks for its tool call once: asked again, it gets the run it started.
  Interface: the tool-call routes, the work routes with the call route, `request_session_tool_call`,
  `session_run`, `session_runs`, `allow_step`, which lets an approved step leave and queues its run,
  `hold_person`, the person a run acts for, `step_of` and `mark_step`, the record's read and marking
  of a step, `running_tool`, `call_of`, `fail`, which fails the waiting and queued runs of the tools
  a revocation covers with its reason and cancels their approvals, `end_step`, which ends a step
  rejected or expired and its run once its attempt ended waiting, `canonical`, `judge`,
  `holds_nul`, `person_of`, the person a run acts for, whoever reads it, `person_in`, that person
  read in the transaction that records the run's call, and `Sessions`. A run's
  first start is recorded, with its tool call metered, in the transaction that hands it out, and
  each attempt's end, with its compute, in the transaction that moves the run out of `running`,
  through `RunRecorder`, which the record serves with metering. A tool call refused for having no
  Grant, which answers `404` and makes no run, a body that is not one tool call or whose input is
  not a JSON object without NUL characters, which answers `400` (`invalid`), and a read of a tool
  call that is not the token's person's, are recorded with that person, within the record's cap. A tool call's run is stored,
  and a tool call read, in a transaction that first checks the token still counts.
- **record** owns `record_entry`, `record_content` and `chain_head`: an entry per approval opened
  (`approval.pending`), answered (`approval.approved` or `approval.rejected`) or expired
  (`approval.expired`), per external call
  (its content, the call's body, kept apart) and per external call's answer (its content, the
  answer with the credential struck), per run's first start (`run.started`, once per run), per
  attempt of a run that ended waiting (`run.waiting`), per finished run, per redemption of an
  invitation,
  per approval of a version's changes, naming the version, per credential entered, per revocation,
  per app added or removed, per call a revocation refused and per call marked uncertain; per project
  an operator made (`project.created`) and deploy credential it was issued
  (`deploy_credential.issued`), each naming the operator, and a deploy credential the person it
  deploys for, if it names one; per version uploaded (`version.deployed`, naming that person on the
  same terms) and per build's end (`version.built`, or `version.refused` with the refusal's code,
  `build` when the build refused the bundle and `manifest` when the manifest it read does not follow
  the project format), each naming the version; and per change of the review setting
  (`review.changed`, its outcome `on` or `off`) and per review of a version's changes
  (`changes.reviewed`, naming the version), each naming its person. Each of these is written in the transaction
  of the change it records. Entries are never updated or deleted, except by the
  retention role once a year old. Each project's entries are numbered (`seq`) in the order they
  commit, with no gap: every append moves the project's chain head (`chain_head`), made by its
  first append, and writes its number, and its transaction holds the head's row until it commits.
  So a transaction takes every other lock it needs before its first append, and none after: a call
  marks its step sent, and its outcome marks it answered, before their entries; a model call's
  outcome holds its session's row before its entry; an answer lets its step leave or ends its run
  before it records the answer; and an approval opened is recorded last, once its session's row is
  held. An entry refused as one already recorded takes no number, since it is tried in a savepoint
  rolled back with it. Each append also notifies `xor_record` with its project's id, delivered at
  commit. Entries recorded before numbering keep no `seq`. An entry names the run it is about; for
  a refused sign-in to
  `console`, the issuer and subject of the person refused; for what a project admin did, the person
  who acted; for a model call, the person of its session; and for a revocation and each refusal it
  caused, the revocation. An approval's answer names the person who asked, the person who answered,
  as who approved it when approved, and the tree's version and node; its expiry, the person who
  asked; an external call, the person who asked and, for an approved write, who approved it with
  which version and node; a model call, the person who asked; and a run's first start and each
  attempt's end, the person the run acts for as who asked. Each refusal of a person a
  platform token names, of a tool call (`tool_call.refused`), an approval's read or answer
  (`approval.refused`), a session's route (`session.refused`), or a run's call at the call route or
  here (`external_call.refused`, with the run, the person the run acts for), and of a project admin
  by the review setting, approving a version's changes (`changes.refused`, with the version) or
  turning it on (`review.refused`), names the person and why, up to 5 per person an hour (`REFUSALS_MAX`): the count and the entry are one transaction that
  holds that person's refusals alone, and past the cap the refused request gets the same answer and
  leaves no entry, so no answer says the cap was reached. A refusal of an end user's route is
  counted and written in a transaction that first checks their platform token still counts; once
  it does not, nothing is recorded and the request gets the token's `401`. A run that acts for no one, made before
  runs named their person, keeps no `external_call.refused` entry. A call is recorded
  only as a step the call route let out: its run is running, its tool uses the endpoint, the
  endpoint's Grant applies, its connector has a live credential, and its request names a step of
  the run that is allowed, neither waiting, rejected, expired nor sent, with the request's sequence and endpoint and
  the body's facts in canonical form; the entry names the step, which is marked sent in the
  transaction that records the call, so it leaves once. `egress` reports each recorded connector
  call's outcome, its answer with the credential struck or uncertain, which is kept once per step,
  as an `external_call.answered` entry with the answer as content or an `external_call.uncertain`
  entry, with its step marked answered or uncertain in the same transaction; a replay reads a
  step's answer back (`step_answer`). A running run's call refused because its Grant or its
  credential was revoked leaves one entry naming its run, the call's sequence and the revocation,
  whether the call route or the record refused it, and only one however often the run asks for that
  call again; any other refusal of a run's call names the person the run acts for, as above. The
  Grant, the credential and the run's calls are
  read and the entry written in one transaction that holds the connector's calls shared, so a revocation, which holds
  them alone, either ended before they are read or waits until the entry commits. A run's call
  carries the sequence its request names, unique per run, so two calls asked at once cannot both
  take one sequence, and a call recorded through a revocation is marked uncertain by its sequence. An entry about what a project
  admin did is written in the transaction of what they did (`record_act`), and so is a change of
  state of tenancy, deploys or governance (`record_change`). A model call is recorded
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
  (`lose_model_call`), so the next attempt asks again. Each entry that meters usage meters it in its
  own transaction, for the person who asked: an external call counts one execution for the person
  its run acts for when it is recorded, a model call's outcome its tokens for the person of its
  session, a run's first start its tool call, and each attempt's end its compute, for the person
  the run acts for. Interface: `record_started` and `record_attempt`, a run's start and each
  attempt's end in runs' transaction, `record_act`, `record_answer`, `record_refused`,
  `record_caller_refused`, `record_failed_runs`, `settled`, `model_calls_settled`, `record_refused_sign_in`,
  `refused_sign_ins`, `session_model_steps`, `lose_model_call`, `model_call_limit`, `ModelCallTime`,
  `record_event_in`, an entry in another module's transaction, `record_change`, a change of
  state in the transaction of the module that made it, `step_answer`, `Turns`, and the
  record, model-call and outcome routes.
- **metering** owns `usage`: one row per record entry, meter and kind, each with a quantity above
  zero and the person who asked, none for usage metered before people were known. Three meters:
  `model_tokens`, per answered model call's outcome entry, by kind of token (`input`, `output`,
  `cache_read`, `cache_write`, `reasoning`), from the usage the provider reported: input counts
  every token the model read, cache reads and writes inside it, and output counts reasoning inside
  it, so a kind the provider did not report, or reported as none, has no row; `executions`, one
  `tool_call` per run, against its `run.started` entry, and one `external_call` per recorded
  external call, against its entry; and `compute`, the `milliseconds` each attempt of a run spent
  in `sandbox`, rounded up, against the entry of how it ended, a replay's included. Rows are only
  added, in the transaction of the entry they meter, so a unit is counted once however often its
  run is handed out, its call recorded or its attempt's end reported. The operation API's usage
  route answers a project's totals per meter and kind over a period, from `from`, included, to
  `to`, excluded, both RFC 3339 with an offset, by when each was metered, each also per person who
  asked, only to the operator who made the project. Interface: `PgMetering`,
  `meter_model_tokens`, `meter_execution`, `meter_compute`, `Execution`, `model_tokens_of`, the
  tokens metered against some entries, and the usage route.
- **tenancy** owns `operator_credential`, `project`, `trusted_provider`, `app_client`,
  `invitation`, `project_admin`, `claimed_admin` and `deploy_credential`. Every credential and invitation is a random
  value from PostgreSQL's
  `gen_random_uuid()`, kept only as its `sha256()`. A project is made by an operator, with the OIDC
  providers it trusts, each an `https://` issuer, or an `http://localhost` one where the operator
  set `XOR_CONDUCTOR_LOCAL_ISSUERS`, and the platform's client id there (1 to 255 printable
  characters without whitespace), set only then, and the invitation of its first project admin,
  whose path is that admin's page of `console`, `/console/<project>/invitations/<token>`. A team
  project, made only on an engine with a team issuer (`422` otherwise), is governed by the
  builder's team: it may trust no provider of its own, at most 8 for its apps' end users, gets no
  invitation, and its admins sign in at the team issuer alone, with the engine's client id there;
  whether a project is one is set only when it is made, and conductor may not change it. A deploy credential lets a builder deploy one project for an hour, and another operator's
  project is not found; it names the person it deploys for, whom the operator states by issuer and
  subject and the engine believes, or no one, as a deploy from CI asks: that person is of the team
  issuer on a team project, or of a provider the project trusts (`422` otherwise), and identity
  finds or adds them as a sign-in does, in the transaction that makes the credential. Each project
  and deploy credential is recorded with the operator who made it, and a credential with its
  person, in the transaction that makes it. Each provider's client secret is sealed by the operator's
  tool for the
  project's key and stored once: the sealing route answers the project's key, which tenancy reads
  from `vault` through its `CredentialStore` port, with a fresh random ticket kept on the
  provider's row, replacing any earlier one; the client-secret route accepts a sealed secret only
  while that provider has none stored and only with its ticket, spends the ticket whatever `vault`
  answers, passes the sealed bytes to `vault` unopened, and marks the secret stored only once
  `vault` stored it. Both routes hold the provider's row (`FOR UPDATE`) from the check until the
  ticket is issued or spent, so two requests about one secret never interleave, and a stored
  secret is never replaced, so the operator cannot lock the project admins out. A person becomes a
  project admin of a project that is not a team project only by redeeming an invitation, which a
  redemption uses up: `project_admin` keeps their issuer and subject with the invitation, and
  conductor may only add such a row, never change or remove one. A team project's admins are the
  people whose last sign-in at the team issuer carried a role claim naming it: `claimed_admin` keeps
  each with the claim's time, a sign-in whose claim names the project writing or refreshing the row
  and one whose claim does not deleting it, and no invitation counts there; which source a project
  uses is read in the same query as its admins, and the deploy API counts its admins by it. An app of a trusted provider is listed by its issuer and client id there,
  added and removed only as a project admin's acts; its secret, a random value from
  `gen_random_uuid()`, is shown once and kept only as its `sha256()`, and an exchange compares the
  secret presented with every app of that client id. A unique index over every project's rows lets
  one project only list an issuer's client id, and the project's own platform client there is
  refused; performing `add_app` answers each refusal with `409` and the error's `reason`,
  `app_listed` or `platform_client`, which no other answer carries, so `console` tells them
  apart. Removing an app deletes its row holding its tokens alone (a transaction-scoped advisory
  lock per project and client id, which each exchange and each token's check holds shared), so each
  is judged wholly before or after it; adding it again writes a new `added_at`. Interface:
  `install`, `operator_valid`, `deploy_credential` (a deploy credential's id and person, while it
  deploys its project), `project_admins`, `sign_in_client`
  (the client id a sign-in through a provider uses, refusing, by name, a provider whose secret is
  not stored, and the engine's at the team issuer for a team project), `trusted_issuers`,
  `is_team_project`, `keep_claim`, `open_invitation`, `redeem`, `is_project_admin`,
  `operated_project` (the project an operation route names, when its operator made it), `add_app`, `remove_app`, `authenticated_app`, `app_added`,
  `is_app`, the operation routes and `console`'s route of the apps. Its `CredentialStore` port is
  served by conductor's client of `vault`
  (`vault.rs`), which credentials uses too.
- **deploys** owns `version` and `version_artifact`. An upload with a deploy credential of the
  project adds a version that starts building, numbered one past the last, kept with that
  credential and the person it names (`deployed_by`), which never change; a credential of another
  project is not found, since it is looked up inside the path's project. `sandbox` takes the oldest
  building version, and taking it changes nothing, so a build whose process stopped is handed out
  again. The build sends the component it compiled, `application/wasm` of at most 64 MiB, which is
  stored, or replaces the one it sent before, only while the version builds, with the version's
  row held, so no component replaces an active or refused version's; then its result, whose
  manifest names the component's SHA-256. The result makes the version active, in one transaction
  with the version's row held, only if the stored component has that SHA-256; otherwise it answers
  409 and the version still builds, so it is handed out again. The component of an active version
  is answered to `sandbox` by its version, for that version's runs. An upload is recorded as
  deployed, and a build's end as built or refused, in the transaction that keeps it. The manifest it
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
  that name and kind, as credentials answers it, who deployed it, and its review as governance
  answers it: whether the setting requires one, the approvals its changes hold that did not pass
  them, and how many more they need, none unless it is the newest active version and its changes
  wait. Interface: the deploy routes, `console`'s route of
  the waiting version, `newest_uses` and `newest_uses_in`, its read in another module's
  transaction, `newest_agent`, an agent of the newest version with its model, provider and the
  tools it offers, in its order, `kept_component`, the SHA-256 of a version's component, read in
  another module's transaction, and the
  work routes for builds, their components and the projects with work.
- **identity** owns `person`, `sign_in`, `console_session`, `governance_token` and `act`. A sign-in starts at one of
  the project's providers whose client secret is stored: `egress` answers the provider's
  authorization endpoint and key set, and a provider it answers without an authorization endpoint,
  one it believes only for its key set, is refused as one it cannot believe; `openidconnect`,
  without an HTTP client of its own, makes the authorization request, a code flow with PKCE
  (`S256`), the `openid` scope only, a state and a nonce. The browser gets the cookie `__Host-xor_sign_in` (`HttpOnly`, `Secure`,
  `SameSite=Lax`, `Path=/`), `<project id>.<random value>`, and the sign-in keeps only the random
  value's hash, for 10 minutes and one use. The provider's return completes the sign-in only from
  the browser holding that cookie and with its state: `egress` exchanges the code with the project's
  client secret, and the ID token must be signed with RS256 by a key of the provider's set, asked
  again once by its key id when the set does not hold it, and name the provider as issuer, the
  platform's client id as audience, the sign-in's nonce, and an expiry not yet past. Redeeming an
  invitation names the person a project admin; any other sign-in opens a session only for one, and
  anyone else is refused, with a record entry naming their issuer and subject and no person kept,
  at most 5 entries per person an hour. At the team issuer, `egress` exchanges the code with a
  client assertion (RFC 7523) in place of a secret: signed EdDSA with the engine's own key, naming
  it by its RFC 7638 thumbprint, with the engine's client id as `iss` and `sub`, the token endpoint
  the issuer's discovery document names as `aud`, a random `jti`, and an expiry 60 seconds on. The
  ID token gets the same checks, then its `xor_project_admin` claim, a list of at most 256 project
  ids, counts only when it names this project: the person is then kept and named a project admin,
  and otherwise their `claimed_admin` row is deleted and they are refused as anyone else is. A session, cookie `__Host-xor_session` (`SameSite=Strict`),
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
  transaction. A governance client starts a sign-in with `authorize`, a top-level navigation naming
  the client, one of its redirect addresses, its `state`, its PKCE `S256` challenge and, optionally,
  the issuer (the project's only one otherwise), a `login_hint` passed on to the provider, an
  invitation or an act; an unknown client or an address it did not register is answered 400 and
  the browser is sent nowhere. The sign-in is made as console's, and its row also keeps the client,
  the address, the `state` and the challenge. Once its person is admitted, the callback sends the
  browser back to that address with a one-time code, 32 random bytes kept only as their SHA-256,
  for 60 seconds, and the client's `state`; a refusal goes back with `error=access_denied`, its
  `reason` and the `state`. The client trades the code at `governance/token`, a form with its
  verifier and no other credential, once, for its client and address, while its person is still a
  project admin, for a governance token: a JWT access token like a platform token, signed by the
  same keys, with `<origin>/v1/projects/<project>/governance` as audience, the client's id, the
  person's `auth_time`, and a random id naming its row in `governance_token`, which keeps whom it
  names, through which client, when it was issued and expires by the database's clock, and when a
  sign-out ended it, never a token; each new token deletes the project's rows expired over a day
  ago. Every failure of the trade answers `invalid_grant`. Every governance route takes the project
  admin a governance token names (`Governor`): signed by a key kept, of the kind `at+jwt`, of this
  platform for the path's project's governance API, its row unexpired and not ended, its client
  still registered and its person still a project admin, checked again on every request; any other
  token answers the same 401, and someone no longer a project admin 403. Without `Authorization`
  the session cookie is taken, checked as before, and every one of its requests that changes
  something needs the `Origin` too (`governed`); a request with both is refused. Every body but the
  trade's is JSON. The governance routes alone answer across origins (`cross_origin`), and only to
  an origin a registered client lists: a preflight with `204`, allowing `GET` and `POST`,
  `authorization` and `content-type` for 600 seconds, and every other answer with that origin,
  never with credentials, so a page sends no cookie across origins; every answer varies by
  `Origin`, and any other origin or route gets no CORS header. `governance` reads the token's person, and `governance/sign-out` ends that token
  or, with `{"all": true}`, every governance token of the person in the project. An act asked with
  a governance token keeps it, and is answered without a sign-in: the client sends its person to
  `authorize` with the act, which only that client may, and the sign-in is made at the act's
  person's issuer with `prompt=login` and `max_age=0`; the code it sends back is never traded, and
  performing the act spends it, with its verifier, through a governance token of the same person
  and client, then as any act. Adding and removing an app are acts too, naming its issuer and
  client id, and adding one answers its secret. The operation API's `readEngineKey` answers the
  engine's own public key, as a JWK named by its thumbprint, to the operator, so the team issuer
  registers it; it is no key of platform or governance tokens.
  An app trades its end user's ID token for a platform token at the token exchange (RFC 8693),
  authenticating with HTTP Basic (RFC 6749, section 2.3.1) as an app the project lists. The ID
  token is checked with `jsonwebtoken`: RS256 only, whatever its header says, with the key its key
  id names in the key set `egress` answers for the app's issuer, asked for by that key id, so no key
  set is kept; exactly that issuer, so Google's bare `accounts.google.com` is refused; the app as
  its `azp`, or else its one `aud`, which must be the app that authenticated and in `aud`; its
  `exp`, `nbf` and `iat` by the database's clock, with 60 seconds of leeway; and its `iat` after the
  person's last sign-out. Only `iss`, `sub`, `aud`, `azp`, `exp`, `nbf` and `iat` are read, and
  every failure answers `invalid_grant`, saying no more. The person is found or added by issuer and
  subject together, and their row is held until the exchange ends, so a sign-out under way finishes
  first and one asked meanwhile waits, then stops the token issued. The platform token is a JWT access token (RFC 9068), `typ: at+jwt`, signed
  with EdDSA by the first key kept and naming it by its RFC 7638 thumbprint, with the platform as
  issuer, `<origin>/v1/projects/<project>` as audience, the person's id, the app's client id and a
  random id; it is issued at the database's second, waiting at most a second for the first second
  after the person's last sign-out and the app's adding, and lasts `XOR_CONDUCTOR_TOKEN_LIFETIME`,
  never past the ID token's `exp`. Nothing keeps it, and no refresh token comes with it. A
  revocation (RFC 7009) of a token traded through the app sets the person's `tokens_after` from the
  database's clock, so every token of theirs issued until then stops, in every app, and so does
  every ID token issued until then; it answers 200 whatever the token was. The keys that check
  platform tokens are published as a JWK Set. Every end user's route takes its person from
  `Authorization: Bearer` (`Bearer`): checked with EdDSA alone and a key kept, `typ: at+jwt`, the
  platform as issuer and the path's project as audience, lasting no longer from its `iat` than
  `XOR_CONDUCTOR_TOKEN_LIFETIME`, so one forged with a key retired at once counts no longer. Then,
  first in each transaction the route opens (`Acting`, a `Caller`), by the database's clock: not
  expired, of a person who has not signed out since, and traded through an app still listed and not
  added again since, holding the app and then the person's row until that transaction ends, so a
  sign-out or the app's removal is wholly before or after what the route changes. Any failure
  answers the same `401`, also once a check of a later transaction of the route fails, and a
  request with `console`'s cookie is refused there. Interface:
  `platform_router`, `governance_router`, `PgIdentity`, `EgressApi`, `Console`, `Address`,
  `Lifetime`, `Governor`, `governed`, `Governing`, `Clients`, `read_clients`, `EmptyBody`,
  `Bearer`, `Acting`, `Caller`, `ActingError`, `EndUser`, `token_counts`, `Signing`, `TokenKeys`
  and `TokenLifetime`.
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
  newest version declares, by the end user whose platform token opens it, who alone reads,
  continues and follows it; anyone else gets `404`, and a session made before sessions had people
  is no one's. Each message,
  by an id the app makes, at most 32 KiB, starts a turn; its id is looked up first, so a message
  sent again gets the sequence it was first kept as, even while its turn is under way, and a new one
  then is refused. Each event is kept once by its origin, with a sequence one past the last, so a
  turn taken up again keeps nothing twice: the message, each whole answer that says something or
  ends the turn, an attempt whose shown text is dropped, each tool call once its answer is recorded,
  its wait for approval with the tree the approval is shown in, its result, and the turn's end with its reason (`answered`,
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
  `t<turn>/a<answer>/c<choice>`, through governance's Grant and approval as any tool call, acting
  for the session's person, never for the agent or the model, since only that person answers its
  approval through the platform API; one the turn does not offer, with
  an input that cannot run, or with no Grant gives the model an error, a run whose call the person
  rejected or whose approval expired gives it `rejected` or `expired`, nothing having been sent, and an output over 64 KiB,
  or a run `sandbox` reports failed as too large to report, gives it `output_too_large`. A turn whose tool call waits for its run lets go of itself and holds
  nothing; the run's end queues it. A turn has at most 16 answers, 16 tool calls per answer, and 15
  minutes not counting its waits for runs. Each kept event is told with `NOTIFY` on
  `xor_session_events`, naming the project, session and sequence. A session's stream, as
  `text/event-stream`, sends each durable event with `id: <seq>`, from after `Last-Event-ID`, and
  its live text as `event: text` with no id and the session step; each replica listens on one
  connection, opened with its first stream, and hands each piece and kept event to the open
  streams of its session, and a stream reads from the database the events after the last it sent,
  once subscribed, so it misses none and sends none twice, and again, with a comment, 15 seconds
  after the last check of its token, however busy it is. Each of those reads checks again, in its
  own transaction, that the platform token that opened the stream still counts, and so does a live
  piece once 15 seconds passed since the last check, reading no event, so none goes ahead of the
  piece; the stream ends once the token does not count, or once it expires. Opening a session, sending a message and reading a
  session or its events each run in one transaction that first checks the token still counts. A
  session has at most 8 streams open on a replica; one more gets `429`, and a stream that closes
  gives its place back. Each refusal of a session's route is recorded with the token's person and
  why (`not_found`, `no_agent`, `invalid`, a body that is not one such request among them, `busy`,
  `too_many_streams`), within the record's cap.
  The trace reads the record, metering, runs and the events' tool calls,
  never content. Interface: `PgAgents`, `EgressModels`, `SessionTurns`, `serve_turns`, `Streams`,
  the platform API's session routes with the stream and the operation API's sessions and trace.

- **events** owns `event`, `feed_head` and `feed_floor`: the engine's event feed. Every numbered
  record entry, once it commits, is copied once as a CloudEvents 1.0 event in structured JSON
  (`specversion`, the entry's id, `source` the platform's `XOR_CONDUCTOR_PUBLIC_URL` and
  `/v1/projects/<project id>`, `type` `xor.` and the entry's kind, `external_call` and `model_call`
  becoming `xor.external_call.recorded` and `xor.model_call.recorded`, `time`, `subject` the run,
  version, approval or revocation it is about, `datacontenttype`, and `seq` and `position` as
  strings of decimal digits). Its `data` names only ids, kinds, outcomes and refusals, declared
  names, numbers and the usage metered against the entry, and its schema refuses any other field:
  record's reader never reads a request's path, a sign-in's issuer or subject, or a content, only
  its id. Each replica starts the writer beside the turns; a session lock on a connection of its
  own elects one, and the others try again every 5 seconds. Elected, it copies each project whose
  chain head is ahead of its place in the feed (`projects_to_feed()`), woken by `xor_record` and by
  a sweep every second, on that connection, in transactions of at most 500 entries that first take
  the feed's lock, set the project and its operator, read the entries from the next `seq` with
  their usage, tools, endpoints and approvals, write them in `seq` order, which gives each its
  position, move the project's place and tell `xor_feed` the last position, so positions commit in
  the order they were given. It runs retention at once, then every hour: `expire_events` deletes
  the events fed before `XOR_CONDUCTOR_EVENTS_RETENTION` ago with every lower position and raises
  each project's floor, and the writer raises the engine's. An operator reads, with its credential,
  the events of every project it runs by position and one project's by `seq` (another operator's
  project is `404`), page by page (`limit` 1 to 500, 100 by default, answering `{events, next}`)
  or streamed after `Last-Event-ID` (`id: <position>` or `id: <seq>`, woken by `xor_feed`, read
  again at each 15-second quiet comment, at most 8 streams per operator on a replica, then `429`).
  Each read sets `xor.operator_id` and reads the floor, the oldest event and the page in one
  statement: a cursor below its floor is `410 {error: "events.gone", oldest}`, one at it or above is
  answered even when nothing is kept after it, and no cursor starts at the oldest event kept. What
  every server-sent stream shares, the session's and the feed's, is in `streams.rs`.
- **callers** owns no table: it tells the internal APIs' callers apart, before a route reads
  anything of a request or reaches the store. It keeps only the SHA-256 of `sandbox`'s and
  `egress`'s keys to conductor, computed with `sha2` at start and for each key presented, and the
  HMAC-SHA256 under `sandbox`'s key, of which each project's own key is the HMAC of the project's
  id as text, sent as `Authorization: Bearer` in unpadded base64url; it computes that HMAC for the
  project in the path and compares in constant time through `hmac`'s own check, so it keeps no
  state for the projects, and every replica of `sandbox` derives the same keys. A route answers
  `401` without a key or with one that is no caller's and not of a project key's form, and `403`
  with another caller's: `sandbox`'s or `egress`'s anywhere but on its own routes, and a project's
  own key, or any key of that form, anywhere but on that project's routes. Interface: `Callers`,
  `admit`, which `conductor serve` layers on every internal route.

`console`'s files are served outside any module (`console.rs`): read whole at start from
`XOR_CONDUCTOR_CONSOLE_DIR`, each project's pages at `/console/<project>/` answered with its
`index.html`, and every file with `Content-Security-Policy: default-src 'none'; script-src 'self';
style-src 'self'; font-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none';
form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'; trusted-types
'none'`, `X-Frame-Options: DENY`, `Cross-Origin-Opener-Policy: same-origin`,
`X-Content-Type-Options: nosniff` and `Referrer-Policy: no-referrer`, so an invitation's token in
its page's address leaves with no request.

A run:

```mermaid
stateDiagram-v2
  [*] --> queued: asked for
  queued --> running: handed out to sandbox, once
  running --> waiting: its attempt ends at a write that waits
  running --> queued: its attempt ends at a write approved meanwhile
  waiting --> queued: its write approved
  waiting --> rejected: its write rejected by the person who asked
  waiting --> expired: its write's approval past its lifetime
  running --> rejected: its attempt ends at a write rejected meanwhile
  running --> expired: its attempt ends at a write whose approval expired meanwhile
  waiting --> failed: its Grant or credential revoked, its approval cancelled
  queued --> failed: its Grant or credential revoked
  running --> succeeded
  running --> failed
  running --> diverged: a replayed call differs from its step
```

A step, one call of a run:

```mermaid
stateDiagram-v2
  [*] --> allowed: a read
  [*] --> waiting: a write
  waiting --> allowed: approved by the person the run acts for
  waiting --> rejected: rejected by the person the run acts for
  waiting --> expired: its approval past its lifetime
  allowed --> sent: recorded, once
  sent --> answered: egress reports its answer
  sent --> uncertain: egress reports it reached no answer
```

## Contracts

Provides the [platform API](../../contracts/external/platform.openapi.json) (the token exchange
with an app's HTTP Basic, its revocation and the keys that check platform tokens; and tool calls
and their approvals, each read with its interface tree and answered with an action node and the
tree's version, sessions with their messages, events and stream, each with an end user's platform
token as a bearer token, answered `401` with `WWW-Authenticate: Bearer error="invalid_token"`
whatever failed), the [governance API](../../contracts/external/governance.openapi.json)
(`console`'s sign-in, sessions, acts, the apps, the version that waits, the Grants, revoking
one, each connector's credential, each declared model provider's key, where a revocation stands
and the review setting, every one of which checks the
session and the project-admin role again, and whose requests that change something must carry the
platform's `Origin` and a JSON body, or are answered `403` and `415`), the
[operation API](../../contracts/external/operation.openapi.json) (projects, team projects among
them, each provider's sealed client secret and deploy credentials, each naming the person who
deploys with it or no one, the engine's own public key, a
project's sessions with each one's trace, and a project's usage over a period, per meter and kind and per person who asked, with the operator's credential
as a bearer token; both APIs name the project and session as `project_id`
and `session_id` where they share a path) and the
[deploy API](../../contracts/external/deploy.openapi.json) (versions, each with who deployed it
and what its review still needs, with a deploy credential), and
the [events API](../../contracts/external/events.openapi.json) (the event feed, with the operator's
credential, its event's `data` the one published schema closed to fields it does not name), on
the same listener, the [project format](../../contracts/external/project.schema.json), the
[work](../../contracts/internal/work.openapi.json) API, its list of projects with work with
`sandbox`'s key (`sandbox`) and each project's routes with that project's own key (`project`), the
[record before sending](../../contracts/internal/record.openapi.json) API with `egress`'s key
(`egress`), each route answering `401` and `403` as `callers` does, and the
[request](../../contracts/internal/signed-request.openapi.json) for each exact call of a run, naming
its step, its sequence and its endpoint, signed with `conductor`'s request key. The work API's call route answers `200` with the decision
(`send`, `replay` with the step's saved answer, `wait`, or `refused` with why), `400` for a call
over its limits, a body over 64 KiB in bytes among them, or whose body is not its facts, and `404`
for a malformed id, and reads up to 146 KiB, as the record does, apart from the API's body limit,
so the longest body escaped its longest is read; a run's result is
`succeeded`, `failed`, `waiting` or `diverged`, with its time in `sandbox`, and `waiting` with no
step that waits answers `409`. Its component route takes a build's component as
`application/wasm` only (`415` otherwise), up to 64 MiB (`413` past it), read apart from the API's
body limit, answers `400` when its bytes cannot be read whole, as when the connection drops, and
`409` once the version no longer builds; a build's result answers `409`
when the component kept for its version does not have the SHA-256 it names. A version's component
is answered `200` as `application/wasm`, and `404` until the version is active. The record API refuses, with `409` and the
reason, a call whose run is not running, whose tool does not use its endpoint, that no applying
Grant allows, whose connector has no live credential, or that is no step the call route let out
(none, one waiting for its approval, one rejected or whose approval expired, one already sent, or
one whose sequence, endpoint or facts differ); a model call that is not the current model step of a running turn, not on the newest
version's provider and model for its agent, without a live key for the provider's name and kind,
or of a session step recorded already; and a call's second outcome. The outcome route takes a
model call's outcome or a connector call's, exactly one. An outcome is at most 2 MiB, and a call
to record at most 146 KiB (`CALL_MAX_BYTES`): its body of at most 64 KiB in bytes, written as a
JSON string in which a byte may take two, beside its signed request. The record answers `403` for a
request `conductor` did not sign for a connector call within its time, and `201` with the call as
it recorded it, its endpoint's method and path and its step's facts in canonical form, all of it
that `egress` sends.
The module `api` builds the first seven documents, the platform API's interface tree schemas and
the project format's schema from the `trees` and `deploys` domains' types with schemars, from the routes' own declarations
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

Consumes the [outbound requests](../../contracts/internal/outbound.openapi.json) API of `egress`,
with the key of its pair with `egress` as a bearer token on every request (`link`'s `with_key`): a
provider's key set, asked again with a key id it did not hold, with its authorization and token
endpoints when a project admin may sign in through it, and the exchange of a sign-in's code, which
`egress` makes with the client secret it opens from `vault`, or, at the team issuer, with the
client assertion conductor signed.

## Data

A project, its versions, and the people who govern it with what they enter:

```mermaid
erDiagram
  OPERATOR_CREDENTIAL ||--o{ PROJECT : "makes"
  PROJECT ||--|{ TRUSTED_PROVIDER : "trusts"
  TRUSTED_PROVIDER ||--o{ APP_CLIENT : "lists"
  PERSON ||--o{ APP_CLIENT : "adds"
  PROJECT ||--o{ INVITATION : "invites"
  PROJECT ||--o{ DEPLOY_CREDENTIAL : "lets deploy"
  PERSON |o--o{ DEPLOY_CREDENTIAL : "deploys with"
  PROJECT ||--o{ VERSION : "deploys"
  DEPLOY_CREDENTIAL |o--o{ VERSION : "uploads"
  PERSON |o--o{ VERSION : "deploys"
  PROJECT ||--o| PROJECT_REVIEW : "sets its review"
  VERSION ||--o{ CHANGES_REVIEW : "is reviewed, once per manifest"
  PERSON ||--o{ CHANGES_REVIEW : "reviews"
  VERSION ||--o| VERSION_ARTIFACT : "keeps the component its build sent"
  INVITATION ||--o| PROJECT_ADMIN : "names, once"
  PERSON ||--o| CLAIMED_ADMIN : "is named by the team issuer's claim"
  PROJECT ||--o{ PERSON : "knows"
  PROJECT ||--o{ SIGN_IN : "starts"
  PERSON ||--o{ CONSOLE_SESSION : "signs in"
  CONSOLE_SESSION ||--o{ ACT : "asks"
  PERSON ||--o{ CONNECTOR_CREDENTIAL : "enters, revokes"
  PROJECT ||--o{ CONNECTOR_CREDENTIAL : "holds, one live per purpose and name"
```

- **operator_credential:** the hash of the operator's credential; no project can read it.
- **project, trusted_provider, invitation, deploy_credential:** a project, and whether the
  builder's team governs it, set only when it is made; each OIDC issuer it
  trusts with the platform's client id there, the ticket issued to seal its client secret and
  whether `vault` stores that secret (a provider trusted before client ids were kept has none);
  the hash of its first project admin's invitation; and the hash of each deploy credential with
  when it expires and the person it deploys for, if it names one (one made before credentials
  named people names none). `xor_conductor` may update only a provider's ticket and stored mark.
- **app_client:** an app of a trusted provider: its issuer and client id there, unique over every
  project, the `sha256()` of its secret, who added it and when. Removing it deletes its row.
  `xor_conductor` may read, add and delete rows.
- **version:** a version's number, state (`building`, `active`, `refused`), bundle, the deploy
  credential it was uploaded with and the person that credential names (none for a version
  uploaded before versions kept them), then the manifest its build read with that text's
  `sha256()`, or the refusal, and the changes that waited when it was kept.
- **project_review:** whether a project requires a review of its versions' changes, who set it and
  when; one row, made the first time it is set. `xor_conductor` may read and add it, and update
  only those three.
- **changes_review:** the first approval of a version's changes that passed nothing, while the
  setting required a review and the version's deploy named no one: the version, its manifest's
  `sha256()`, the project admin and when. `xor_conductor` may only read and add rows.
- **version_artifact:** the component a version's build sent, at most 64 MiB, with its
  `sha256()`, which PostgreSQL computes from the bytes, and when it was stored. `xor_conductor`
  may read and add rows and replace only the component and when it was stored, which it does only
  while the version builds; a version made active before builds sent components has none, and its
  runs fail until the project deploys again.
- **project_admin:** the issuer and subject of the person an invitation named a project admin.
  `xor_conductor` may only read and add rows.
- **claimed_admin:** a person of a team project whose last sign-in at the team issuer carried a
  role claim naming it, with when it last did. `xor_conductor` may read, add and delete rows, and
  update only that time.
- **person:** a person a project knows, by issuer and subject together, so one subject at two
  providers is two people; kept once they are a project admin or trade an ID token through an app,
  with `tokens_after`, until when every token of theirs stops, set at sign-out, the only column
  `xor_conductor` may update. No table keeps a platform token or an app's secret.
- **sign_in:** a sign-in under way: the hash of its cookie's random value, the provider, its state,
  nonce and PKCE verifier, what it is for (`redeem`, `sign_in` or `reauthenticate`) with the
  invitation, or the session and act, it is for, its expiry 10 minutes on, and when it was used.
- **console_session:** the hash of its cookie's random value, its person, the provider's ID and
  access tokens, and its expiry; deleted at sign-out.
- **act:** an act asked in a session: its kind, what it is about (the version and manifest hash it
  approves, the connector whose credential it enters or revokes, the model provider's name and
  kind whose key it enters or revokes, the app's issuer and client id it adds or removes, or whether
  the review setting it sets requires a review), its ticket when it enters a
  credential, when it was asked, the `auth_time` of the sign-in made for it, and when it was
  performed.
- **connector_credential:** a connector's credential or a model provider's key, never its bytes:
  its purpose (`connector` or `model`), the connector's or provider's name, a model key's kind
  (`anthropic` or `openai`), who entered it and when, and once revoked, who revoked it, when, and when `vault` deleted it. At most one is live per
  purpose and name. `xor_conductor` may add
  one, and only mark one revoked or deleted.

What runs, what is recorded and metered, and the agents' sessions:

```mermaid
erDiagram
  VERSION ||--o{ TOOL_GRANT : "approved"
  PERSON ||--o{ TOOL_GRANT : "approves, revokes"
  PERSON ||--o{ RECORD_ENTRY : "acts"
  TOOL_GRANT ||--o{ RUN : "allows"
  VERSION |o--o{ RUN : "runs the component of"
  RUN ||--o{ STEP : "makes, one per sequence"
  STEP ||--o| APPROVAL : "waits on"
  APPROVAL ||--o{ INTERFACE_TREE : "is shown in, one per version"
  PERSON |o--o{ APPROVAL : "answers"
  STEP ||--o{ RECORD_ENTRY : "is recorded, then answered or uncertain, as"
  RUN ||--o{ RECORD_ENTRY : "leaves"
  RECORD_ENTRY |o--o| RECORD_CONTENT : "points to"
  RECORD_ENTRY ||--o{ USAGE : "meters"
  CHAIN_HEAD ||--o{ RECORD_ENTRY : "numbers, per project"
  VERSION |o--o{ RECORD_ENTRY : "is recorded deployed, built, refused or approved as"
  SESSION ||--o{ SESSION_EVENT : "keeps"
  PERSON |o--o{ SESSION : "opens"
  PERSON |o--o{ RUN : "is acted for by"
  PERSON |o--o{ USAGE : "asked for"
  SESSION |o--o{ RUN : "starts, one per session step"
  SESSION |o--o{ RECORD_ENTRY : "records its model calls"
```

- **tool_grant:** a Grant: its id, a tool of a project, its endpoint, `read` or `write`, and,
  once approved, the version and manifest hash approved, the connector's host and credential kind
  and the endpoint's facts, who approved it and when; once revoked, who revoked it and when. A
  revoked Grant is kept, and at most one Grant not revoked names a tool's endpoint.
  `xor_conductor` may add Grants, replace an approved one's values, and mark one revoked.
- **run:** a tool call: its tool, its input, its state, its output, its start-up time in
  `sandbox`, its version, the project's newest active version when it was asked for (a run made
  before runs kept their version names the newest active one made before it), the person it acts
  for (none for a run made before runs kept people), and the agent session and session step that
  started it, if one did, unique per session, and its time in `sandbox` over its attempts; the
  endpoint columns of earlier runs stay, and new runs leave them empty.
- **step:** a call of a run, unique per run and sequence, at most 16: its connector, endpoint,
  method and path, its facts in canonical form, how it was first decided (`send` or `wait`), the
  approval it waits on, and its state (`allowed`, `waiting`, `sent`, `answered`, `uncertain`,
  `rejected`, `expired`).
  `xor_conductor` may read and add steps, and update only a step's approval and state.
- **approval:** the exact effect a write's step waits on, its step (none for an approval opened
  before steps were kept), the person who answers it, the person who asked, its state (`pending`,
  `approved`, `rejected`, `expired` or `cancelled`), when it expires, and once answered, when, by
  whom, with which version of its tree and which node. An approval pending before people answered
  approvals names its run's person, expires a day after the migration, and is shown in no tree, so
  no one reads or answers it and it expires.
- **interface_tree:** each tree an approval was shown in: its version, unique per approval, from
  1, its nodes as the JSON text shown, and the session that showed it, if one did. `xor_conductor`
  may only read and add rows.
- **record_entry, record_content:** what happened, and its content apart. An entry names its run,
  the person who acted, and the revocation it is about or that caused it, when it has them; a run's
  call its sequence, unique per run, and its step, whose outcome (answered or uncertain) is unique
  per step; a call a revocation refused unique per run, revocation and sequence; the person who
  asked, and for an approval and the call it let out the person who approved, with the tree's
  version and node; and a model call's entries its agent session, session step,
  agent, provider, provider kind and model, a model call unique per session step and its outcome
  (answered, failed or uncertain) too, an answer its finish; its `seq`, unique per project; and the
  operator who made it and the version it is about, when it has them. `xor_conductor` cannot
  change or delete either; it may only run `erase_record_content`, which deletes one entry's content
  for a privacy erasure, a function no code calls yet.
- **chain_head:** each project's last `seq`, which only that project's appends move.
  `xor_conductor` may read, add and update rows.
- **event, feed_head, feed_floor:** each event of the feed, by its `position`, given as it is
  written, with its project, `seq`, unique per project, the operator that runs the project, its
  body without its position, and when it was fed; each project's place in the feed, the last `seq`
  copied, and its floor, the highest `seq` retention deleted there; and the engine's floor, one row,
  the highest position retention deleted, 0 at first. `event`'s rows are isolated by
  `xor.operator_id`, not by project, so an operator reads every project it runs and no other, and
  `xor_conductor` may only read and add them. `feed_floor` is no project's: only `xor_conductor`
  reads and raises it.
- **usage:** what a record entry metered: its entry, meter, kind and quantity, above zero, unique
  per entry, meter and kind, each meter with its own kinds, when it was metered, and the person
  who asked (none for usage metered before usage kept people), kept apart from the record, whose
  retention may delete its entries. `xor_conductor` may only read and add rows.
- **session, session_event:** a session's agent, its person (none for a session made before
  sessions kept people), state (`idle`, `working`, `waiting`), latest
  sequence and latest turn: its number, the tools it offers, the model step it asks and whether
  its text was shown, the step whose run ended, its lease, whether it is held and until when, how
  often it was abandoned, when it began and how long it waited for runs; and each event with its
  sequence, turn, kind, body and origin, unique per session. `xor_conductor` may only read and add
  events.

`projects_with_work()` answers which projects have a queued run or a building version, so `sandbox`
starts a process for each, `projects_with_turns()` which have a working turn, so a replica
looks for one to take up, and `projects_with_approvals()` which have a pending approval, so the
sweep expires those past their lifetime, and `projects_to_feed()` whose chain head is ahead of its
place in the feed. They read across every project, so they run with the rights of
`xor_work`, a role that may log in nowhere and reads only `project_id` and `state` of the rows with
work, and `project_id` and `seq` of both heads, through policies of its own; only `xor_conductor` may call them, and they answer only ids.
Each is called in a transaction set to the nil uuid, which no project has
(`database::projects_answered`): a pooled connection otherwise keeps an empty project setting from
its last project's transaction, which the projects' isolation policies cannot read as a uuid.

`expire_events(cutoff)`, retention's, runs with the rights of the tables' owner, which reads and
deletes events and raises each project's floor only through policies of its own; only
`xor_conductor` may call it, and it answers only how many events it deleted and the highest
position.

Every table but `operator_credential` and `feed_floor` has `project_id` with forced row-level
security, by project but for `event`, by its operator; `operator_credential` and `feed_floor` are
restricted tables that only `xor_conductor` reads, through their own policies. `catalog.json`
names the roles, the work functions, the table isolated by its operator and the expiry function
the `catalog` check judges, and `database/roles.sql` creates the roles.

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
of a version no longer the newest is refused. The token exchange's and platform tokens' attacks
have tests named as the attack in `src/identity/tests/exchange.rs`, `end_users.rs` and `apps.rs`,
with fake providers shaped as Google, believed only for its key set, and as Apple, with its claims
as strings, whose tokens the tests sign with `jsonwebtoken`, and in `src/agents/tests/stream.rs`
for the streams a token opened. The event feed's, in `src/events/tests/`: organization isolation
attack 24, an operator reading content or personal data through the events, by
`no_event_of_the_feed_carries_content_or_personal_data_in_postgres`; another operator's project
is not found on every route and its events are never shown
(`another_operators_project_is_not_found_and_its_events_are_never_shown_in_postgres`); and two
writers at once give each event a position after every one committed before it
(`two_writers_at_once_give_each_event_a_position_after_every_one_committed_before_it_in_postgres`). The agent loop's attacks have tests named as what
they defend in `src/agents/tests/attacks.rs`: neither the model nor a tool answers an approval, a
tool result telling the model to write still leaves the write waiting for approval, each tool call
of a session acts for its person, never for the agent or the model, each stop of a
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
`src/agents/tests/attacks.rs`; executions and compute are counted once though a run is handed out
again, its call recorded again or its attempt's end reported again, only for the project whose run
it was, and answered only to the operator who made it, with no difference from the record, per
meter, kind and person, by
`a_tool_call_its_external_call_and_each_attempt_count_once_after_a_replay_or_a_retry_in_postgres`,
`usage_is_counted_for_the_project_whose_call_it_was_and_answered_only_to_its_operator_in_postgres`
and `the_usage_the_operation_api_answers_matches_the_record_with_no_difference_in_postgres` in
`src/metering/tests.rs`, where
`each_attempt_of_a_run_leaves_exactly_one_entry_even_after_a_replay_in_postgres` defends action
record attack 5 for a run's attempts. Code isolation, whose list is `security/code-isolation.md`: a
component is kept only for its own project's building version and answered only for its own
project's active one (`a_component_sent_once_its_version_no_longer_builds_is_refused_in_postgres`
and `a_component_is_kept_and_answered_only_in_its_versions_own_project_in_postgres` in
`src/deploys/tests/components.rs`), a result naming another component's SHA-256 leaves its version
building (`a_result_naming_another_components_sha256_leaves_its_version_building_in_postgres`),
and a run keeps its version's component after a newer deploy
(`a_run_asked_under_one_version_uses_that_versions_component_after_a_newer_deploy_in_postgres` in
`src/runs/tests/versions.rs`). A run's steps, in `src/runs/tests/steps.rs`: a step is sent once
however often its run is resumed or its approval answered, and leaves one entry
(`a_step_is_never_sent_twice_even_when_resumed_or_approved_twice_in_postgres`); a revocation
between a step's approval and its replay lets nothing leave
(`a_revocation_between_the_approval_and_the_replay_lets_nothing_leave_in_postgres`); a replay gets
back only its own run's saved answers
(`a_replay_gets_back_only_its_own_runs_saved_answers_in_postgres`); a call whose facts are not the
approved ones in canonical form, with a field the endpoint does not declare, a key given twice, a
number spelled otherwise or an integer some readers round, is refused by the call route and the
record
(`a_call_whose_facts_are_not_the_approved_ones_in_canonical_form_is_refused_by_both_routes_in_postgres`);
a replayed call that differs from its step ends the run `diverged`, and a step sent with no answer
known is never sent again. The approval of a step's exact effect, in
`src/governance/tests/approvals.rs`: it is read and answered only with the platform token of the
person who asked, never with no token, console's session, another person's token or another
person's approval; of concurrent answers exactly one counts, and a replay is refused; an answer
naming another tree version, or a node that is no action of the tree, is refused and nothing
leaves; one after a rejection or an expiry is refused; an approval expires once, by the sweep or
by its read; the tree an app reads shows the facts the record route checks and `egress` sends; a
builder's markup reaches the tree as a text node; malformed ids get `404`, never a server error;
and each refusal of a known person is recorded with them, up to five an hour, as each session
route's refusal is (`src/agents/tests/sessions.rs`). A rejected or expired write ends with nothing
sent and the model told (`src/agents/tests/turns.rs`), and a revocation cancels a waiting run's
approval (`src/governance/tests.rs`). The hash chain and its seal are not built yet.

## Use cases

Requesting a tool call, the route of the platform API:

```mermaid
sequenceDiagram
  participant H as runs http adapter
  participant A as runs application
  participant G as governance
  participant S as PgRuns
  H->>H: Bearer: the platform token's signature and claims, or 401
  H->>H: the body, one tool call whose input is a JSON object without NUL, or 400 recorded invalid
  H->>A: request_tool_call(acting, tool, input)
  A->>G: decide: the tool's Grant, and the newest version it applies in
  alt no Grant applies
    A->>A: record tool_call.refused with the person, within the cap, once the token counts
    H-->>H: 404, or 401
  else
    A->>S: begin, then hold the app and the person's row: the token counts by the database's clock, or 401
    A->>S: create the run of that version for the person, queued, and commit
    H-->>H: 202 with the run, queued
  end
```

Handing out work, for `sandbox`:

```mermaid
sequenceDiagram
  participant H as runs http adapter
  participant A as runs application
  participant S as PgRuns
  participant D as deploys
  H->>A: hand_out_work(project)
  A->>S: claim the oldest queued run, marking it running
  opt the run has a version
    A->>D: the SHA-256 of the component its build kept
  end
  H-->>H: 200 with the run, its tool, input, version and component's SHA-256, 204, or 404 for a malformed project
```

Answering a write's step, the route of the platform API, in one transaction:

```mermaid
sequenceDiagram
  participant H as governance http adapter
  participant A as governance application
  participant G as PgGovernance
  participant T as trees
  participant R as record
  participant Q as runs
  H->>H: Bearer: the platform token's signature and claims, or 401
  H->>H: the body's tree version and node, or 400
  H->>A: answer(acting, approval, version, node)
  A->>G: hold the app and the person's row: the token counts by the database's clock, or 401
  A->>G: the approval's run
  A->>Q: hold the run's row: the person it acts for, or 404 for anyone else
  A->>G: hold the approval's row: its step, state and whether its lifetime passed
  alt pending past its lifetime
    A->>G: mark expired
    A->>Q: end the step and, if its attempt ended waiting, the run as expired, its session told
    A->>R: record approval.expired with the person who asked
    H-->>H: 409
  else answered, expired, cancelled, another version or no action of the tree
    H-->>H: 409
  else
    A->>T: the newest tree it was shown in: the node's action
    A->>G: mark approved or rejected, with the person, version and node
    A->>R: record approval.approved or approval.rejected with who asked, who answered and the node
    alt approved
      A->>Q: the step waiting to allowed, and the run waiting to queued if its attempt ended
    else rejected
      A->>Q: the step waiting to rejected, and the run waiting to rejected if its attempt ended, its session told
    end
    H-->>H: 200 with the approval and its tree
  end
  opt refused
    H->>R: record approval.refused with the person and why, within the cap
  end
```

Deciding a call a run asks for, for `sandbox`:

```mermaid
sequenceDiagram
  participant H as runs http adapter
  participant A as runs application
  participant S as PgRuns
  participant C as record and governance
  H->>A: ask_call(project, run, sequence, endpoint, body)
  A->>S: the run's tool while running
  alt not running
    H-->>H: 200, refused not_running
  else running
    A->>C: the endpoint its tool uses by that name, its effect and facts, its Grant, the credential
    A->>A: the body's facts in canonical form, or 400
    A->>S: hold the run's row: its step at that sequence, how many it has, whether one waits
    alt a saved step
      A->>C: an answered step's answer
      H-->>H: 200, replay, send an allowed one judged again, wait, or refused diverged or uncertain
    else not used, revoked, out of sequence or past 16
      opt its Grant or credential revoked
        A->>C: call.refused entry naming the run and the revocation, once
      end
      H-->>H: 200, refused with why
    else a read
      A->>S: save the step, allowed
      H-->>H: 200, send with the request naming the step
    else a write
      A->>S: save the step, waiting
      A->>C: open the approval of its exact effect, for the person who asked, and show its first tree
      A->>S: the session keeps tool_waiting with the approval and its tree, once
      H-->>H: 200, wait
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
  H->>A: record_call(request, step, sequence, body)
  A->>Q: tool of the run while running
  alt not running
    A-->>H: refused, 409
  else running
    A->>S: begin a transaction holding the connector's calls shared
    A->>G: in it: the endpoint its tool uses, its Grant, the credential
    A->>Q: in it: the step the request names
    alt not the endpoint the tool uses by that name
      A-->>H: refused, 409
    else its Grant or credential revoked
      A->>S: call.refused entry naming the run and the revocation, once
      A-->>H: refused, 409
    else no allowed step with that sequence, endpoint and facts
      A-->>H: refused, 409
    else it may leave
      A->>S: content and external_call entry naming its step, in the held transaction
      A->>Q: mark the step sent
      A-->>H: 201 with the entry's id
    end
  end
```

Taking a connector call's outcome, for `egress`, in one transaction:

```mermaid
sequenceDiagram
  participant H as record http adapter
  participant A as record application
  participant S as PgRecord
  participant Q as runs
  H->>A: record_call_outcome(project, entry, answered or uncertain)
  A->>S: the external_call entry's run and step, or 404
  A->>S: external_call.answered with the answer as content, or external_call.uncertain, once per step
  A->>Q: mark the step answered or uncertain, only if sent, or 409
  A-->>H: 201 with the outcome's entry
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
  G->>S: hold the project's review, then its setting and the version's review
  G->>D: the newest version, its hash, uses and deployer, in the same transaction
  alt another version or hash
    G-->>H: refused, 409, the act left to perform
  else the setting on, and the person deployed it or reviewed it already
    G->>R: record changes.refused with the person and why, within the cap
    G-->>H: refused, 403 review.deployer or 409 review.same_person, the act left to perform
  else the setting on, and its deploy named no one nor was it reviewed
    G->>S: the version's review by the person
    G->>R: record changes.reviewed with the person, in the same transaction
    I->>I: mark the act performed
    H-->>H: 200, one more approval needed
  else
    G->>S: a Grant per tool and endpoint, with the version's values
    G->>R: record changes.approved with the person, in the same transaction
    I->>I: mark the act performed
    H-->>H: 200, none needed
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

Trading an end user's ID token for a platform token, the token exchange:

```mermaid
sequenceDiagram
  participant H as identity tokens adapter
  participant A as identity application
  participant T as tenancy
  participant E as egress
  participant S as PgIdentity
  H->>A: exchange(project, HTTP Basic, form)
  A->>T: the app with that client id and secret, held shared, or invalid_client
  A->>A: the form: RFC 8693's fields, an id_token, or invalid_request
  A->>E: the app's issuer's key set, by the token's key id
  A->>A: verify with jsonwebtoken: RS256, the key, issuer, aud and azp
  A->>S: the database's second: exp, nbf, iat, with 60 seconds of leeway
  A->>S: find or add the person, held until the end, whose last sign-out is before iat
  A->>S: wait for the first second after their sign-out and the app's adding
  A->>A: sign the platform token, EdDSA, lasting at most the ID token
  H-->>H: 200 with the token, or 400, 401 and 502, never kept by a cache
```

Completing a sign-in, the provider's return to the governance API's callback:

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
