# egress

The only way out of the platform: it sends a run's call to its external system with the
connector's credential, only after `conductor` recorded the call, and strikes the credential from
what it answers, in every form an external system may echo it: raw (also in JSON that escapes `/`), base64 (also inside a Basic
pair), percent-encoded or form-encoded, as in an error address. It serves flow 1, the governed
write.

## How it works

`egress` listens on `XOR_EGRESS_ADDRESS` (`0.0.0.0:8080` by default). It reaches `conductor`'s
internal listener at `XOR_EGRESS_CONDUCTOR_URL`, `vault` at `XOR_EGRESS_VAULT_URL` with the service
key in the file `XOR_EGRESS_VAULT_KEY_FILE` as its bearer credential, and each
connector's external system at its base URL in `XOR_EGRESS_CONNECTORS`, a JSON object of connector
names to base URLs; it refuses to start when any is missing or invalid. Every connection goes
through the `link` crate, which reaches only its configured base URL, follows no redirect, uses
no proxy, and reads at most 64 KiB of an external system's answer.

```mermaid
flowchart LR
  http["calls http adapter: POST /v1/calls"]
  calls["calls: send_call"]
  conductor["conductor adapter: record before sending"]
  vault["vault adapter: the connector's credential"]
  external["connectors adapter: the external systems"]
  http -- "a run's call" --> calls
  calls -- "1. record" --> conductor
  calls -- "2. credential" --> vault
  calls -- "3. send" --> external
```

**calls** owns nothing persistent. `send_call` records the call, then opens the credential of its
connector, then sends it with `Authorization: Bearer <credential>`, and replaces every occurrence of
the credential in the answer's body with `[credential]`. If `conductor` refuses the call or cannot
be asked, nothing is sent. A `Secret` never prints itself in a debug form. Interface: `router`,
`Ports`, `EgressPorts`, and the adapters `ConductorRecorder`, `VaultCredentials` and `Connectors`.

## Contracts

Provides `POST /v1/calls` of the [signed request](../../contracts/internal/signed-request.openapi.json)
contract: `{request, body}` answers `200 {status, body}` or `502 {error}` when nothing was sent.
Consumes the [record before sending](../../contracts/internal/record.openapi.json) and
[credential](../../contracts/internal/credential.openapi.json) APIs; it asks `vault` with
`purpose: "connector"`. The request is not signed yet,
so `egress` does not check who issued it.

The module `api` builds the signed-request document from that route's own declaration (utoipa and
utoipa-axum), with the request `conductor` issues taken from `crates/protocol`; its tests fail
when the document differs byte for byte from the committed file, or when the served route answers
a status or body the document does not declare, against a local fake of `conductor`, `vault` and a
connector.

## Sensitive zones

External calls and credentials, whose attack lists are `security/external-calls.md` and
`security/credentials.md` in the system's direction repository.

## Use cases

```mermaid
sequenceDiagram
  participant H as calls http adapter
  participant A as send_call
  participant C as ConductorRecorder
  participant V as VaultCredentials
  participant X as Connectors
  H->>A: the call
  A->>C: record it
  alt refused or no answer
    A-->>H: not recorded, 502, nothing sent
  else 201
    A->>V: the connector's credential
    A->>X: method and path below the base URL, with the credential
    X-->>A: status and body
    A-->>H: the answer with the credential struck, 200
  end
```
