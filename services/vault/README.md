# vault

The credential store: it keeps each project's credentials sealed for that project's own key, and
gives `egress` the one credential a call's connector or an OIDC code exchange needs, so no tool,
app or model ever holds one. It serves flow 1, the governed write; flow 2, where the operator makes
a project with the client secret of each OIDC provider it trusts, sealed by the operator's tool;
and flow 3, where a project admin enters a connector's credential, sealed in their browser, and
`conductor` has it deleted once they revoke it.

## How it works

`vault migrate` runs its migrations as `xor_vault_migrator`, from
`XOR_VAULT_MIGRATION_DATABASE_URL`. `vault serve`, the default, listens on `XOR_VAULT_ADDRESS`
(`0.0.0.0:8080` by default) and connects to its own database as `xor_vault` from
`XOR_VAULT_DATABASE_URL`, a role that owns nothing and cannot bypass row-level security; every
table is confined to the project in `xor.project_id`. It reaches OpenBao at
`XOR_VAULT_OPENBAO_URL` with the token in the file `XOR_VAULT_OPENBAO_TOKEN_FILE`, and knows its
callers by the service keys in the files `XOR_VAULT_CONDUCTOR_KEY_FILE` and
`XOR_VAULT_EGRESS_KEY_FILE`, which must differ. `XOR_VAULT_CREDENTIALS` is optional: a JSON object
of project ids to objects of connector names to credentials, in plain text, each reaching only its
own project's connector. It refuses to start when a setting is missing or invalid.

```mermaid
flowchart LR
  http["http adapters: each route answers one caller"]
  callers["callers: admit"]
  keys["keys: project_key, open"]
  credentials["credentials: store_sealed, delete_sealed, open_credential"]
  postgres[("PostgreSQL: project_key, sealed_credential, spent_ticket")]
  openbao["OpenBao Transit: xor-master"]
  configured["configured source: XOR_VAULT_CREDENTIALS"]
  http -- "the service key" --> callers
  http --> keys
  http --> credentials
  credentials -- "opens through" --> keys
  credentials -- "a connector without a sealed one" --> configured
  keys -- "wraps and unwraps the private key" --> openbao
  keys --> postgres
  credentials --> postgres
  callers -- "sha256 of the key" --> postgres
```

**callers** knows `conductor` and `egress` by the SHA-256 of their service keys, which PostgreSQL
computes at start and for each request, and admits a request only when its
`Authorization: Bearer` key is the one its route answers: no known key is `401`, the other
caller's key is `403`. Interface: `admit`, `known`, `Caller`, `Callers`, `PgHasher`.

**keys** owns `project_key`: one X25519 key pair per project, made the first time `conductor` asks
for it. Only its public key is kept in clear; the private key is kept wrapped by OpenBao's Transit
engine with the master key `xor-master`, through the `link` crate, and is unwrapped at every
opening and never cached. Sealing is HPKE in base mode with DHKEM(X25519, HKDF-SHA256),
HKDF-SHA256 and AES-128-GCM, and an empty AAD. Interface: `router`, `Keys`, `KeysError`,
`Sealing`, `OpenBaoTransit`, `PgKeys`.

**credentials** owns `sealed_credential` and `spent_ticket`. It stores one sealed credential per
request, of at most 4 KiB, under its entry (a connector's name, or an OIDC provider's issuer): it
checks the format, refuses a ticket already spent, then opens the bytes once with the `info` of
that project, purpose, name and ticket, with the project's current key, and drops what they hold.
It keeps only the sealed bytes and spends the ticket in the same transaction; a ticket stays spent
after its credential is deleted or replaced. To `egress`, it opens a connector's sealed
credential, else the configured one, and an OIDC client's secret only when sealed. A `Credential`
never prints its secret in a debug form. Interface: `router`, `ConfiguredCredentials`,
`Credential`, `PgSealed`.

## Contracts

Provides the [credential](../../contracts/internal/credential.openapi.json) API, each route under
its caller's bearer key:

- `GET /v1/projects/{project}/key`, for `conductor`, answers the project's key id and public key.
- `PUT /v1/projects/{project}/credentials/{purpose}/{name}`, for `conductor`, takes one
  [sealed credential](../../contracts/external/sealed.schema.json) and answers `201` when the
  entry had none, `204` when it replaced one, `400` when it is not the format, `409` when its
  ticket was spent, `413` over 4 KiB and `422` when it does not open as that entry.
- `DELETE` on the same path, for `conductor`, answers `204`, or `404` when there is none.
- `POST /v1/credentials`, for `egress`, takes `{purpose: "connector", request}` with the
  [request](../../contracts/internal/signed-request.openapi.json) for one exact call, or
  `{purpose: "oidc-client", project_id, issuer}`, and answers `{secret}`, or `404`.

Every route also declares `401`, `403` and `500`. The module `api` builds the credential document
from the routes' own declarations (utoipa and utoipa-axum), and the sealed format's JSON Schema
from `crates/protocol`'s type (schemars), at version `0.1.0`. Its tests fail when either differs
byte for byte from the committed file, or when a served route answers a status or body the
document does not declare. The database's roles are `database/roles.sql`, and `catalog.json` gives
the architecture checks its roles and settings.

## Sensitive zones

Credentials, whose attack list is `security/credentials.md` in the system's direction repository.
Each attack vault defends has its own test in `src/api/tests/attacks.rs` or `src/api/tests.rs`.

## Use cases

Storing a sealed credential, which `conductor` relays from a sealer that read the project's key:

```mermaid
sequenceDiagram
  participant C as conductor
  participant H as credentials http adapter
  participant A as store_sealed
  participant K as keys
  participant B as OpenBao Transit
  participant D as PostgreSQL
  C->>H: PUT the sealed credential, with its key
  H->>H: admit conductor only
  H->>A: the entry and the bytes
  A->>A: one sealed credential of the format, at most 4 KiB
  A->>D: was the ticket spent?
  A->>K: open with the entry's info
  K->>D: the project's current key
  K->>B: unwrap its private key
  K-->>A: what the bytes hold, or not opened
  A->>D: spend the ticket, keep only the sealed bytes
  H-->>C: 201 or 204, else 400, 409, 413 or 422
```

Opening a credential for a call:

```mermaid
sequenceDiagram
  participant E as egress
  participant H as credentials http adapter
  participant A as open_credential
  participant K as keys
  participant S as configured source
  E->>H: POST /v1/credentials, purpose and entry
  H->>H: admit egress only
  H->>A: the project and the entry
  alt sealed credential stored
    A->>K: open with the entry's info
    K-->>A: the credential
  else a connector without one
    A->>S: its project's configured credential
  end
  H-->>E: 200 with the secret, or 404
```
