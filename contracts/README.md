# contracts

The schemas of what crosses between Xor's units. They serve flow 1, the governed write: a tool
call, its approval, the run handed to `sandbox`, the call recorded by `conductor` before `egress`
sends it, the credentials `conductor` stores sealed in `vault` and the one `vault` gives `egress`; the start of flow 2, the deploy: projects
with the OIDC providers they trust, each provider's client secret sealed by the operator's tool,
deploy credentials, versions, their builds and the project format; for flow 3, the requests
`egress` makes to a project's OIDC providers for `conductor`; and what a project admin governs
through the governance API, with a governance client, since the engine serves no page: a version's
changes approved, each connector's credential sealed by the client and entered, and a Grant or
credential revoked.

## How it works

Two flat folders hold every schema: `external/`, what each release publishes, and `internal/`,
what passes only between Xor's units and is never published. Each file is `<contract>.<format>`:
`.openapi.json` for an HTTP API (OpenAPI 3.1 in JSON), `.asyncapi.json` for events,
`.schema.json` for JSON Schema and `.wit` for a WebAssembly interface; `tools/schema`'s test fails
on any other layout. Internal contracts are never published.

Every `.openapi.json` file is generated from the code of the unit that provides it, never edited by
hand: its module `api` builds the document with utoipa and utoipa-axum from the routes' own
declarations and the wire types' schemas, its version included, and writes it with
`moon run repo:contracts`. Each document holds every schema it uses, each with `examples`, and
points into no other file but a published JSON Schema beside it, as
`../external/<name>.schema.json`. `project.schema.json` is generated the same way, from
`conductor`'s `deploys` domain types with schemars, with its own `x-version`, whose major is the
manifest's `format`; `sealed.schema.json`, from `crates/protocol`'s `Sealed` by `vault`, with its
own `x-version`. `tool.wit` is written by hand: it is the tool interface's own source, and
both sides' bindings are generated from it.

| Test | What fails it |
|---|---|
| each provider's `its_documents_are_committed` | a document that differs byte for byte from what the code generates; `moon ci` reruns it when a contract or the code changes |
| each provider's `api` response tests | an answer of a served route whose status the document does not list, or whose body breaks that status's schema |
| `tools/schema/tests/contracts.rs` | another layout, a `$ref` that does not resolve inside its document or a published JSON Schema, an example that breaks its schema, a published answer that refuses unknown fields, but an event's `data`, closed so nothing holding content or personal data enters it unnoticed, or an internal schema that accepts them |
| `crates/protocol`'s test | an internal wire type that does not read and write its examples unchanged |

`tools/schema` validates JSON with jsonschema, as JSON Schema Draft 2020-12, the dialect of
OpenAPI 3.1, formats included.

## Contracts

| Contract | Schema | Provider | Consumers |
|---|---|---|---|
| Tool interface: a project's component, its `manifest` and `run` exports, and its calls by endpoint name | [external/tool.wit](external/tool.wit) | `sandbox` | projects' components |
| Platform API: the token exchange, where an app trades its end user's ID token for a platform token with its HTTP Basic, the token's revocation and the keys that check it; and tool calls, approvals and agent sessions, each with an end user's platform token | [external/platform.openapi.json](external/platform.openapi.json) | `conductor` | apps, the end-to-end test |
| Governance API: a governance client's sign-in of a project admin at a project's OIDC providers for a governance token, the admin acts signed in again for (approving a version's changes, entering a connector's credential sealed for the project's key, revoking one, adding or removing an app, turning the review setting on or off), the apps a project trusts, the version that waits with its changes, the Grants and revoking one, each connector's credential, where a revocation stands, and the review setting | [external/governance.openapi.json](external/governance.openapi.json) | `conductor` | governance clients, the end-to-end test |
| Operation API: projects with the OIDC providers they trust and the platform's client id at each, or governed by the builder's team through the engine's team issuer, each provider's client secret sealed and stored once, the engine's own public key, deploy credentials, each naming the person who deploys with it or no one, a project's sessions with their traces, and a project's usage over a period per meter, kind and person who asked, with the operator's credential | [external/operation.openapi.json](external/operation.openapi.json) | `conductor` | operators, `cli`, the end-to-end test |
| Events: every entry of each project's action record, once it commits, as a CloudEvents 1.0 event without content, read by the operator that runs the project, by position across its projects or by `seq` in one, page by page or streamed after `Last-Event-ID`, a cursor retention passed answered `410` with the oldest kept; an event's `data` names only ids, kinds, outcomes, declared names, numbers and usage, and refuses any field its schema does not name | [external/events.openapi.json](external/events.openapi.json) | `conductor` | operators |
| Deploy API: versions, what waits for a project admin, which declared model providers need a key, who deployed each and what its review still needs, with a deploy credential | [external/deploy.openapi.json](external/deploy.openapi.json) | `conductor` | builders, the end-to-end test |
| Project format: the manifest a project's build reads: connectors, tools with their input schemas, model providers, models and agents | [external/project.schema.json](external/project.schema.json) | `conductor` | projects, through the SDK; the end-to-end test's fixtures |
| Sealed credential: a credential sealed with HPKE for one project's key, purpose, name and ticket | [external/sealed.schema.json](external/sealed.schema.json) | `vault` | sealers (`cli` and the end-to-end test for OIDC client secrets, governance clients for connectors' credentials), `conductor`, which passes it on unopened |
| Work: which projects have work; each project's runs, with their version's component, each call a run asks for, decided `send`, `replay` with its step's saved answer, `wait` for its approval or `refused`, a replayed call that diverges from its saved step among them, which ends the run `diverged`, and how each attempt ended; and its builds, the component each build sends before its result, and an active version's component, which its runs load their tool from | [internal/work.openapi.json](internal/work.openapi.json) | `conductor` | `sandbox` |
| Signed request, not signed yet, and `egress`'s call endpoint | [internal/signed-request.openapi.json](internal/signed-request.openapi.json) | `conductor` issues the request, `egress` serves the endpoint and generates the document | `sandbox`, `egress`, `vault` |
| Record before sending: a run's call, refused unless the run is running, the call is its own, an applying Grant allows it, its connector's credential is live, and it is a step the call route let out, never sent, with the same facts; and a connector call's outcome, the external system's answer or uncertain, kept as its step's answer | [internal/record.openapi.json](internal/record.openapi.json) | `conductor` | `egress` |
| Credential: a project's key, sealed credentials stored and deleted one per request, and one credential opened, each route for its own caller's service key | [internal/credential.openapi.json](internal/credential.openapi.json) | `vault` | `conductor`, `egress` |
| Outbound requests: a trusted OIDC provider's key set, with its authorization and token endpoints when a project admin may sign in through it, and the exchange of an authorization code with the project's client secret or a client assertion `conductor` signed, each provider reached only at its configured base URL, and a key set configured at another origin only there | [internal/outbound.openapi.json](internal/outbound.openapi.json) | `egress` | `conductor`, for the sign-ins of governance clients, and for the team issuer's code exchange with the engine's client assertion |
