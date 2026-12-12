# vault

The credential store: it gives `egress` the one credential a request's connector needs, so no
tool, app or model ever holds one. It serves flow 1, the governed write.

## How it works

`vault` listens on `XOR_VAULT_ADDRESS` (`0.0.0.0:8080` by default) and reads its credentials from
`XOR_VAULT_CREDENTIALS`, a JSON object of connector names to credentials, in plain text; it refuses
to start when that setting is missing, empty or not such an object. Sealed credentials, the key
service and checking who asks are not built yet.

```mermaid
flowchart LR
  http["credentials http adapter: one credential per request"]
  credentials["credentials: open_credential"]
  configured["configured source: XOR_VAULT_CREDENTIALS"]
  http -- "the request's connector" --> credentials
  credentials -- "looks up" --> configured
```

**credentials** owns nothing persistent: it reads the configured credentials. A `Credential` never
prints its secret in a debug form; it is revealed only in the answer to `egress`. Interface:
`router`, `ConfiguredCredentials`, `Credential`.

## Contracts

Provides the [credential](../../contracts/internal/credential.openapi.json) API: `POST
/v1/credentials` with the [request](../../contracts/internal/signed-request.openapi.json) for one
exact call answers `{secret}`, or `404` when its connector has none, with the wire types of
`crates/protocol`. The module `api` builds that document from the route's own declaration
(utoipa and utoipa-axum); its tests fail when it differs byte for byte from the committed file, or
when the served route answers a status or body the document does not declare.

## Sensitive zones

Credentials, whose attack list is `security/credentials.md` in the system's direction repository.

## Use cases

```mermaid
sequenceDiagram
  participant E as egress
  participant H as credentials http adapter
  participant A as open_credential
  participant S as configured source
  E->>H: POST /v1/credentials with the request
  H->>A: the request's connector
  A->>S: its credential
  S-->>A: the credential, or none
  H-->>E: 200 with the secret, or 404
```
