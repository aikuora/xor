# contracts

The schemas of what crosses between Xor's units. They serve flow 1, the governed write: a tool
call, its approval, the run handed to `sandbox`, the call recorded by `conductor` before `egress`
sends it, and the credential `vault` gives `egress`.

## How it works

Each schema lives in its standard format next to the others: OpenAPI 3.1, written in JSON, for
HTTP APIs, and WIT for the tool interface. Every schema in `components.schemas` carries
`examples`. `tools/schema` validates JSON against the subset of JSON Schema these files use, and
its test `tools/schema/tests/contracts.rs` proves every `$ref` resolves and every example conforms.
The internal contracts' wire types live in `crates/wire`, shared by every provider and consumer,
and its test reads and writes every example with them; `conductor`'s tests do the same for the
platform API's types. Internal contracts sit under `internal/` and are never published.

## Contracts

| Contract | Schema | Provider | Consumers |
|---|---|---|---|
| Tool interface | [tool.wit](tool.wit) | `sandbox` | tools |
| Platform API: tool calls and approvals | [platform/openapi.json](platform/openapi.json) | `conductor` | apps, the end-to-end test |
| Work | [internal/work/openapi.json](internal/work/openapi.json) | `conductor` | `sandbox` |
| Signed request, not signed yet, and `egress`'s call endpoint | [internal/signed-request/openapi.json](internal/signed-request/openapi.json) | `conductor` (the request), `egress` (the endpoint) | `sandbox`, `egress`, `vault` |
| Record before sending | [internal/record/openapi.json](internal/record/openapi.json) | `conductor` | `egress` |
| Credential | [internal/credential/openapi.json](internal/credential/openapi.json) | `vault` | `egress` |
