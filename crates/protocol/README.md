# protocol

The wire types of the internal contracts and of the sealed credential format, one per schema, shared by the unit that provides each
contract and the units that consume it, so the two sides cannot drift apart. It serves flow 1, the
governed write, and flow 3, where `conductor` signs project admins in through `egress`.

## How it works

```mermaid
flowchart LR
  schemas["contracts/internal: the schemas and their examples"]
  protocol["protocol: one type per schema"]
  units["conductor, vault, egress, sandbox, cli"]
  protocol -- "tested against every example of" --> schemas
  units -- "read and write with" --> protocol
```

**protocol** owns nothing. Each type declares its own OpenAPI schema with utoipa, its limits and
examples included, and reads only that schema's fields, refusing any other; checking what the
values mean is the receiving unit's job. The one check it shares is `is_uuid`,
since every id in the internal contracts is a UUID. Interface: `Request`, `Call`, `Answer`, `Error`,
`Recorded`, `CredentialRequest`, `ModelProvider` with `PROVIDER_NAME_MAX_CHARS`, `Credential`,
`ProjectKey`, `Work`, `RunResult`, the call route's `AskedCall` and `CallDecision` with
`CALL_ENDPOINT_MAX_CHARS`, `CALL_BODY_MAX_CHARS` and `CALL_REFUSALS`, the outbound
requests' `OidcProviderRequest`, `OidcProvider`, `OidcTokenRequest` and `OidcToken` with their
limits, the model call types below, `is_uuid`, and `one_of`, the schema of a string with a closed set of values.

`OidcProvider.key_set` and `OidcToken.response` are JSON objects, the provider's key set and token
response as it answered them; their own fields are the provider's, so `protocol` checks only that
each is an object. `OidcTokenRequest` and `OidcToken` never derive `Debug`, so a code, a verifier or
a token cannot be printed.

`Sealed` is the sealed credential format, `{format, key, ticket, kind, enc, ciphertext}` with its
bytes in unpadded base64url, of at most `SEALED_MAX_BYTES`, where `kind` is present only on a model
key; its schema is a published JSON Schema
generated with schemars, which the credential and operation documents point to
(`SEALED_SCHEMA_REF`); `cli` writes it when it seals an OIDC client secret.
`sealed_info` gives the HPKE `info` a credential is sealed and opened with: the canonical JSON of
`{format, kind, name, project, purpose, ticket}`, keys sorted, without whitespace, `kind` only for
a model key. The AAD is empty. `Purpose` names what a sealed credential is for: `connector`,
`oidc-client` or `model`; `ProviderKind` names a model provider's API, `anthropic` or `openai`.

The record API's model calls: `ModelCallRecord`, a model call about to leave, naming its project,
agent session, session step, agent, provider, model and `Fingerprint`, the SHA-256 hashes of its
tools, instructions and at most `FINGERPRINT_MESSAGES_MAX` messages; and `Outcome`, its
`ModelCallOutcome`, exactly one of `ModelAnswer` (its text, `Choice`s, the provider's `replay`,
`Finish` and `Usage`, each token count present only when the provider reported it) or
`ModelFailure` (a `FailureCode` and, when the provider said so, the seconds to wait), at most
`OUTCOME_MAX_BYTES`, 2 MiB.

The outbound requests' model calls: `ModelCallRequest`, what `conductor` asks `egress` to send,
naming the same project, session, step, agent, provider and model, and its `ModelCall`: the
instructions, the `Message`s (by `role`: `user` text, an `assistant` turn with its `Choice`s and
the `replay` its provider gave, or the `results` of each `ToolResult`, `Returned` or
`ToolFailed` with its `ToolError`), at most `MODEL_CALL_TOOLS_MAX` `Tool`s, the output tokens
(at most `OUTPUT_TOKENS_MAX`) and an optional `Reasoning` effort, the whole request at most
`MODEL_CALL_MAX_BYTES`, 8 MiB. The answer is newline-delimited JSON, one `ModelLine` a line:
`text` (a `TextPiece`), `choice`, then `end` with the recorded entry or `failed` with its
`ModelFailure`.

## Contracts

The types of [work](../../contracts/internal/work.openapi.json),
[signed request](../../contracts/internal/signed-request.openapi.json),
[record](../../contracts/internal/record.openapi.json),
[credential](../../contracts/internal/credential.openapi.json) and
[outbound requests](../../contracts/internal/outbound.openapi.json), and the published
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
