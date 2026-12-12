# contracts

The schemas of what crosses between Xor's units. They serve flow 1, the governed write: a tool
call, its approval, the run handed to `sandbox`, the call recorded by `conductor` before `egress`
sends it, and the credential `vault` gives `egress`.

## How it works

Two flat folders hold every schema: `external/`, what each release publishes, and `internal/`,
what passes only between Xor's units and is never published. Each file is `<contract>.<format>`:
`.openapi.json` for an HTTP API (OpenAPI 3.1 in JSON), `.asyncapi.json` for events,
`.schema.json` for JSON Schema and `.wit` for a WebAssembly interface; `tools/schema`'s test fails
on any other layout. Every schema in `components.schemas` carries
`examples`. `tools/schema` validates JSON against the subset of JSON Schema these files use, and
its test `tools/schema/tests/contracts.rs` proves every `$ref` resolves and every example conforms.
The internal contracts' wire types live in `crates/protocol`, shared by every provider and consumer,
and its test reads and writes every example with them; `conductor`'s tests do the same for the
platform API's types. Internal contracts sit under `internal/` and are never published.

## Contracts

| Contract | Schema | Provider | Consumers |
|---|---|---|---|
| Tool interface | [external/tool.wit](external/tool.wit) | `sandbox` | tools |
| Platform API: tool calls and approvals | [external/platform.openapi.json](external/platform.openapi.json) | `conductor` | apps, the end-to-end test |
| Work | [internal/work.openapi.json](internal/work.openapi.json) | `conductor` | `sandbox` |
| Signed request, not signed yet, and `egress`'s call endpoint | [internal/signed-request.openapi.json](internal/signed-request.openapi.json) | `conductor` (the request), `egress` (the endpoint) | `sandbox`, `egress`, `vault` |
| Record before sending | [internal/record.openapi.json](internal/record.openapi.json) | `conductor` | `egress` |
| Credential | [internal/credential.openapi.json](internal/credential.openapi.json) | `vault` | `egress` |
