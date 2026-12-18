# protocol

The wire types of the internal contracts and of the sealed credential format, one per schema, shared by the unit that provides each
contract and the units that consume it, so the two sides cannot drift apart. It serves flow 1, the
governed write.

## How it works

```mermaid
flowchart LR
  schemas["contracts/internal: the schemas and their examples"]
  protocol["protocol: one type per schema"]
  units["conductor, vault, egress, sandbox"]
  protocol -- "tested against every example of" --> schemas
  units -- "read and write with" --> protocol
```

**protocol** owns nothing. Each type declares its own OpenAPI schema with utoipa, its limits and
examples included, and reads only that schema's fields, refusing any other; checking what the
values mean is the receiving unit's job. The one check it shares is `is_uuid`,
since every id in the internal contracts is a UUID. Interface: `Request`, `Call`, `Answer`, `Error`,
`Recorded`, `CredentialRequest`, `Credential`, `ProjectKey`, `Work`, `RunResult`, `is_uuid`, and
`one_of`, the schema of a string with a closed set of values.

`Sealed` is the sealed credential format, `{format, key, ticket, enc, ciphertext}` with its bytes
in unpadded base64url, of at most `SEALED_MAX_BYTES`; its schema is a published JSON Schema
generated with schemars, which the credential document points to (`SEALED_SCHEMA_REF`).
`sealed_info` gives the HPKE `info` a credential is sealed and opened with: the canonical JSON of
`{format, name, project, purpose, ticket}`, keys sorted, without whitespace. The AAD is empty.
`Purpose` names what a sealed credential is for: `connector` or `oidc-client`.

## Contracts

The types of [work](../../contracts/internal/work.openapi.json),
[signed request](../../contracts/internal/signed-request.openapi.json),
[record](../../contracts/internal/record.openapi.json) and
[credential](../../contracts/internal/credential.openapi.json), and the published
[sealed credential](../../contracts/external/sealed.schema.json). Its test reads and writes every
example of every one of these schemas unchanged, and every example its own schema declares.

## Use cases

```mermaid
sequenceDiagram
  participant P as provider
  participant T as protocol type
  participant C as consumer
  P->>T: build the value
  T->>C: JSON, as its schema says
  C->>T: read it, refusing unknown fields
```
