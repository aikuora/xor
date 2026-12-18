# conductor

The decider: it governs tool calls, hands each approved run to `sandbox` once, and records every
external call before `egress` sends it. It also makes the operator's projects with the OIDC
providers they trust, passes each provider's client secret, sealed by the operator's tool, to
`vault` unopened, makes the credentials that let a builder deploy a project, keeps each version a
builder deploys with the manifest its build read, and answers what waits for a tenant admin. It
serves flow 1, the governed write, and the start of flow 2, the deploy.

## How it works

`conductor migrate` runs the embedded migrations as the role that owns the tables. `conductor
install`, connected as the application role, makes the operator's credential at first start and
prints it, the only time it is shown; Compose runs it after the migrations. `conductor serve`
serves the platform API (`XOR_CONDUCTOR_PLATFORM_ADDRESS`, `0.0.0.0:8080` by default) and
the internal APIs for the platform's own units (`XOR_CONDUCTOR_INTERNAL_ADDRESS`, `0.0.0.0:8081`),
connected as the application role (`XOR_CONDUCTOR_DATABASE_URL`), which owns nothing and cannot
bypass row-level security. Each query runs in a transaction that sets `xor.project_id`, so it sees
only its project's rows. It reaches `vault` at `XOR_CONDUCTOR_VAULT_URL` with its service key, read
from the file `XOR_CONDUCTOR_VAULT_KEY_FILE` (a Compose secret), never from the environment
itself. It refuses to start with a missing or invalid setting.

```mermaid
flowchart LR
  runs["runs: tool calls, work, results"]
  governance["governance: Grants, approvals"]
  record["record: append-only entries"]
  runs -- "decide, open approval" --> governance
  governance -- "queue an approved run" --> runs
  governance -- "record the approval" --> record
  runs -- "record how a run ended" --> record
  record -- "is this the running run's call?" --> runs
  tenancy["tenancy: operator, projects, providers, deploy credentials"]
  deploys["deploys: versions, builds, what waits"]
  vault(["vault"])
  deploys -- "may this credential deploy? how many tenant admins?" --> tenancy
  tenancy -- "project key, sealed client secret" --> vault
```

Each module has `domain`, `application`, `ports` and `adapters` folders, and its `mod.rs` is its
public interface; the `layers` check keeps it so.

- **governance** owns `tool_grant` and `approval`. A Grant names a tool's one endpoint (connector,
  the endpoint's name, method, path) and whether it reads or writes; a write waits for the approval of its exact effect
  (the tool and its input), which is answered once. Interface: `decide`, `open_approval`, and the
  route that approves.
- **runs** owns `run`. Interface: the tool-call routes, the work routes, `queue` and
  `running_call`.
- **record** owns `record_entry` and `record_content`: an entry per approval, per external call
  (its content, the call's body, kept apart) and per finished run. Entries are never updated or
  deleted, except by the retention role once a year old. Interface: `record_event` and the record
  route.
- **tenancy** owns `operator_credential`, `project`, `trusted_provider`, `invitation` and
  `deploy_credential`. Every credential and invitation is a random value from PostgreSQL's
  `gen_random_uuid()`, kept only as its `sha256()`. A project is made by an operator, with the OIDC
  providers it trusts, each an `https://` issuer and the platform's client id there (1 to 255
  printable characters without whitespace), set only then, and the invitation of its first tenant
  admin; a deploy credential lets a builder deploy one project for an hour, and another operator's
  project is not found. Each provider's client secret is sealed by the operator's tool for the
  project's key and stored once: the sealing route answers the project's key, which tenancy reads
  from `vault` through its `CredentialStore` port, with a fresh random ticket kept on the
  provider's row, replacing any earlier one; the client-secret route accepts a sealed secret only
  while that provider has none stored and only with its ticket, spends the ticket whatever `vault`
  answers, passes the sealed bytes to `vault` unopened, and marks the secret stored only once
  `vault` stored it. Both routes hold the provider's row (`FOR UPDATE`) from the check until the
  ticket is issued or spent, so two requests about one secret never interleave, and a stored
  secret is never replaced, so the operator cannot lock the tenant admins out. Interface:
  `install`, `deploy_allowed`, `tenant_admins`, `sign_in_client` (the client id a sign-in through
  a provider uses, refusing, by name, a provider whose secret is not stored), `VaultApi` and the
  operation routes.
- **deploys** owns `version`. An upload with a deploy credential of the project adds a version that
  starts building, numbered one past the last; a credential of another project is not found, since
  it is looked up inside the path's project. `sandbox` takes the oldest building version, and
  taking it changes nothing, so a build whose process stopped is handed out again. The manifest it
  reports is read into the project format: an unknown format or field refuses the version, naming
  it, and so do names, hosts, paths or references outside the format's rules or counts over their
  limits. A kept manifest, with its text's hash, is compared with the project's newest active
  version for the changes that wait for a tenant admin: a connector that is new or whose host or
  credential kind changed, an endpoint that is new or whose method, path, effect or facts changed,
  and a tool that is new or uses an endpoint it did not use before; what is removed waits for no
  one. A version is `active` once kept; the newest active one is the project's. Interface: the
  deploy routes, and the work routes for builds and for the projects with work.

```mermaid
stateDiagram-v2
  [*] --> waiting: a write is asked for
  [*] --> queued: a read is asked for
  waiting --> queued: approved
  queued --> running: handed out to sandbox, once
  running --> succeeded
  running --> failed
```

## Contracts

Provides the [platform API](../../contracts/external/platform.openapi.json) (tool calls and approvals), the
[operation API](../../contracts/external/operation.openapi.json) (projects, each provider's sealed
client secret and deploy credentials, with the operator's credential as a bearer token) and the
[deploy API](../../contracts/external/deploy.openapi.json) (versions, with a deploy credential), on
the same listener, the [project format](../../contracts/external/project.schema.json), the
[work](../../contracts/internal/work.openapi.json) API, the
[record before sending](../../contracts/internal/record.openapi.json) API, and the
[request](../../contracts/internal/signed-request.openapi.json) for each run's exact call, not
signed yet. The module `api` builds the first five documents, and the project format's schema from the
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
its service key as a bearer token: a project's key, and storing a provider's client secret in the
[sealed credential](../../contracts/external/sealed.schema.json) format, its issuer
percent-encoded as one path segment. `vault`'s refusals become the operation API's own answers:
not of the format `400`, a spent ticket `409`, over 4 KiB `413`, not opening `422`, and anything
else, a wrong key included, `502`.

## Data

```mermaid
erDiagram
  TOOL_GRANT ||--o{ RUN : "allows"
  RUN ||--o| APPROVAL : "waits on"
  RUN ||--o{ RECORD_ENTRY : "leaves"
  RECORD_ENTRY |o--o| RECORD_CONTENT : "points to"
  OPERATOR_CREDENTIAL ||--o{ PROJECT : "makes"
  PROJECT ||--|{ TRUSTED_PROVIDER : "trusts"
  PROJECT ||--o{ INVITATION : "invites"
  PROJECT ||--o{ DEPLOY_CREDENTIAL : "lets deploy"
  PROJECT ||--o{ VERSION : "deploys"
```

- **tool_grant:** a tool of a project, its endpoint, and `read` or `write`.
- **run:** a tool call: its input, its endpoint, its state, its output and its start-up time in
  `sandbox`.
- **approval:** the exact effect a write waits on, `pending` or `approved`.
- **record_entry, record_content:** what happened, and its content apart. `xor_conductor` cannot
  change or delete either; it may only run `erase_record_content`, which deletes one entry's content
  for a privacy erasure, a function no code calls yet.

- **operator_credential:** the hash of the operator's credential; no project can read it.
- **project, trusted_provider, invitation, deploy_credential:** a project; each OIDC issuer it
  trusts with the platform's client id there, the ticket issued to seal its client secret and
  whether `vault` stores that secret (a provider trusted before client ids were kept has none);
  the hash of its first tenant admin's invitation; and the hash of each deploy credential with
  when it expires. `xor_conductor` may update only a provider's ticket and stored mark.

- **version:** a version's number, state (`building`, `active`, `refused`), bundle, then the
  manifest its build read with that text's `sha256()`, or the refusal, and the changes that wait.

`projects_with_work()` answers which projects have a queued run or a building version, so `sandbox`
starts a process for each. It reads across every project, so it runs with the rights of
`xor_work`, a role that may log in nowhere and reads only `project_id` and `state` of the rows with
work through policies of its own; only `xor_conductor` may call it, and it answers only ids.

Every table but `operator_credential` has `project_id` with forced row-level security;
`operator_credential` is a restricted table that only `xor_conductor` reads, through its own
policy. `catalog.json` names the roles and the work function the `catalog` check judges, and
`database/roles.sql` creates the roles.

## Sensitive zones

Approvals, the action record and organization isolation, whose attack lists are
`security/approvals.md`, `security/action-record.md` and `security/organization-isolation.md` in
the system's direction repository: a deploy credential is checked inside its project, so one of
another project is not found, and a provider's stored client secret is never replaced, so an
operator cannot lock a project's tenant admins out
(`an_operator_replacing_a_stored_client_secret_is_refused_in_postgres`). Identity, rejection and
expiry, the hash chain and its seal are not built yet: the platform API takes requests and
approvals without identity.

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
  H-->>H: 200 with the work and its request, 204, or 404 for a malformed project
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

Recording a call before it leaves, for `egress`:

```mermaid
sequenceDiagram
  participant H as record http adapter
  participant A as record application
  participant Q as runs
  participant S as PgRecord
  H->>A: record_call(request, body)
  A->>Q: endpoint of the run while running
  alt not running, or not its endpoint
    A-->>H: refused, 409
  else its own call
    A->>S: content and external_call entry, one transaction
    A-->>H: 201 with the entry's id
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
