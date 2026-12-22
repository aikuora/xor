# egress

The only way out of the platform. It sends a run's call to its external system with the
connector's credential, only after `conductor` recorded the call, and strikes the credential from
what it answers, in every form an external system may echo it: raw (also in JSON that escapes `/`), base64 (also inside a Basic
pair), percent-encoded or form-encoded, as in an error address. It serves flow 1, the governed
write. It also reaches the OIDC providers a project trusts for `conductor`, which signs project admins
in with them in flow 3: each provider's authorization endpoint and key set, and the exchange of an
authorization code with the project's client secret, which never leaves `egress`. And it sends an
agent session's model call to its model provider through rig, only after `conductor` recorded it,
with the key `vault` opens for that provider, and streams the answer back line by line with the key
struck from every line.

## How it works

`egress` listens on `XOR_EGRESS_ADDRESS` (`0.0.0.0:8080` by default). It reaches `conductor`'s
internal listener at `XOR_EGRESS_CONDUCTOR_URL`, `vault` at `XOR_EGRESS_VAULT_URL` with the service
key in the file `XOR_EGRESS_VAULT_KEY_FILE` as its bearer credential, each
connector's external system at its base URL in `XOR_EGRESS_CONNECTORS`, a JSON object of connector
names to base URLs, and each trusted OIDC provider at its base URL in `XOR_EGRESS_PROVIDERS`, a JSON
object of issuers to base URLs, such as `{"http://localhost:5556/dex": "http://dex:5556"}`.
`XOR_EGRESS_PROVIDERS` may be absent or empty, for a platform with no provider; each issuer and each
base must be an http or https URL, and an issuer has no query or fragment. Each kind of model
provider is reached at its official address, `https://api.anthropic.com` for `anthropic` and
`https://api.openai.com/v1` for `openai`, unless `XOR_EGRESS_MODEL_PROVIDERS`, a JSON object of
kinds to base URLs such as `{"anthropic": "http://model:8080"}`, replaces the whole table: a kind
it leaves out is not reached at all, and set to nothing it is as if unset. Each base must be an http or https URL with no query or
fragment. `XOR_EGRESS_MODEL_CALL_TIME` is how long a model's answer is read, from asking it: a
duration such as `90s` or `10m`, positive and at most `600s`, the default, and the same as
`conductor`'s `XOR_CONDUCTOR_MODEL_CALL_TIME`, so `conductor` never takes a call for lost while
`egress` may still post its outcome; only a test that waits for a lost call shortens it. It refuses
to start when any setting is missing or invalid. Every connection goes
through the `link` crate, which reaches only its configured base URL, follows no redirect, uses
no proxy, and reads at most 64 KiB of an external system's or an OIDC provider's answer. `egress`
turns on `link`'s `tls` feature, so it reaches model providers over HTTPS, verified against the
system's certificate authorities, which its image carries.

```mermaid
flowchart LR
  conductor_in["conductor"]
  sandbox["sandbox"]
  http["calls http adapter: POST /v1/calls"]
  calls["calls: send_call"]
  oidc_http["oidc http adapter: POST /v1/oidc/provider, POST /v1/oidc/token"]
  oidc["oidc: provider, exchange"]
  conductor["conductor adapter: record before sending"]
  vault["vault adapters: the connector's credential, the client secret"]
  external["connectors adapter: the external systems"]
  providers["providers adapter: each provider at its configured base URL"]
  models_http["models http adapter: POST /v1/models/calls"]
  models["models: call_model"]
  records["conductor adapter: record the model call, then its outcome"]
  keys["vault adapter: the provider's model key"]
  rig["rig adapters: Messages or Responses, over link"]
  sandbox -- "a run's call" --> http
  http --> calls
  calls -- "1. record" --> conductor
  calls -- "2. credential" --> vault
  calls -- "3. send" --> external
  conductor_in -- "a provider, a code exchange" --> oidc_http
  oidc_http --> oidc
  oidc -- "discovery, key set, token" --> providers
  oidc -- "client secret" --> vault
  conductor_in -- "a session's model call" --> models_http
  models_http --> models
  models -- "1. record" --> records
  models -- "2. key" --> keys
  models -- "3. stream" --> rig
  models -- "4. outcome" --> records
```

**calls** owns nothing persistent. A call's request is one `conductor` issued for one call of a
run, naming its sequence within the run, which egress passes unchanged to the record, so the record
judges that call and no other. `send_call` records the call, then opens the credential of its
connector, then sends it with `Authorization: Bearer <credential>`, and replaces every occurrence of
the credential in the answer's body with `[credential]`. If `conductor` refuses the call or cannot
be asked, nothing is sent. A `Secret` never prints itself in a debug form. Interface: `router`,
`Ports`, `EgressPorts`, and the adapters `ConductorRecorder`, `VaultCredentials` and `Connectors`.

**oidc** owns, in memory only, what it keeps of each provider. It reaches a provider only at the
base URL configured for its issuer: it reads the discovery document at `<base URL><issuer's
path>/.well-known/openid-configuration`, believes it only when its `issuer` is exactly the
configured issuer and its `authorization_endpoint`, `token_endpoint` and `jwks_uri` each have the
issuer's origin (scheme, host and port), and then reaches the key set and the token endpoint at
their path under the base URL, never at the address the document gives. It keeps a provider's
endpoints and key set 5 minutes per issuer; asked with a key id the kept set lacks, it asks the
provider again only when it last asked at least a minute ago, and otherwise answers the kept set; a
provider that failed is asked again only after a minute too. One request at a time asks a given
provider. Every address, each configured issuer and base URL and each endpoint a discovery
document names, is read at the edge with `link`'s `Url` (http or https only, and an issuer or base
without a query or fragment), so the domain compares origins without parsing. The domain reads no
clock: the time comes through the `Clock` port, a monotonic clock in `SystemClock` and a clock the
tests move by hand. A code exchange opens the project's client secret
from `vault` (`purpose: "oidc-client"`) and posts the authorization-code grant
(`application/x-www-form-urlencoded`, with the code, the redirect URI and the PKCE verifier) to the
token endpoint. The client authenticates with `client_secret_basic`, the HTTP Basic pair whose id
and secret `link` form-encodes first as RFC 6749 section 2.3.1 says, when the provider's
`token_endpoint_auth_methods_supported` lists it or is absent, since every provider must support it,
`OpenID` Connect makes it the default and it keeps the secret out of a form a provider may log; with
`client_secret_post` otherwise. The provider's token response is answered as it came, unless it
holds the secret raw, JSON-escaped or form-encoded, which egress refuses. `ClientSecret` and the
grant never print themselves in a debug form, and no error names the secret. Interface: `router`,
`Oidc`, `Ports`, `OidcPorts`, `Providers`, `providers` (the configured map read at the edge),
`Clock`, and the adapters `ProviderLinks`,
`VaultSecrets` and `SystemClock`.

**models** owns nothing persistent. `CallModel` reads the request at the edge, at most 8 MiB
(`MAX_MODEL_CALL_BYTES`): ids are UUIDs, the agent and provider names are lowercase names, the
model id is letters, digits and `.`, `_`, `:` or `-` only, so it can never carry a path, a query
or an encoded `..` into the provider's address, and the conversation is one a provider answers.
It refuses a kind it has no address for, then records the call in `conductor` with the SHA-256
fingerprint of its tools, instructions and messages; only a recorded call goes on. Its answer runs
on a task of its own, so whoever stops reading never stops the record: it opens the key from
`vault` (`purpose: "model"`, with the provider's name and kind, so a key sealed for another kind
under the same name never opens), then streams the call through rig 0.47.2 to the kind's API,
chosen by the kind and never the name: `anthropic` is Anthropic's Messages API and `openai`
OpenAI's Responses API. The cache asks for the short retention and is ignored where unsupported,
and a reasoning effort is rig's `Reasoning::Effort`. rig's transport is `link`, through rig's
`HttpClientExt`, so a provider's answer is cut at 16 MiB (`ANSWER_BYTES`), 600 seconds
(`ANSWER_TOTAL`) and 120 seconds of silence (`ANSWER_SILENCE`), and the whole answer at 600 seconds
(`ANSWER_TIME`), or the shorter `XOR_EGRESS_MODEL_CALL_TIME`; each limit is injectable for the
tests. Text is told as it arrives; a tool choice
only once whole, at the end of its block; usage and why the answer ended only from the end of the
stream. The model's reasoning is never told. Every form of the key (raw, JSON-escaped,
percent-encoded, form-encoded and base64, also inside a longer encoded text) is struck from each
line and from the outcome, even split across pieces: at most the longest form less one byte, and
never over 64 KiB, waits for what follows it. The outcome, the answer or its failure, is posted to
`conductor` before the last line, `end` or `failed`, and posted again while `conductor` cannot be
reached or answers with anything but its recording or a refusal, as while it restarts, after 0.1
seconds and then twice as long each time, up to 2 seconds, until the call's limit counted from
when its answer started, so an answer that ended late is posted again only for what is left of
that limit; a refusal is not posted again. A failure is one of 11 codes:
`key_refused`, `not_permitted`, `no_balance`, `rate_limited` (with the seconds the provider's
`Retry-After` asked for), `model_not_found`, `input_too_long`, `reasoning_refused`,
`provider_refused`, `provider_unavailable`, `answer_too_large` and `answer_too_slow`; each is read
from the provider's status and its own error shape. `Key` never prints itself in a debug form.
Interface: `router`, `CallModel`, `Ports`, `ModelPorts`, `Addresses`, `ANSWER_LIMITS`, and the
adapters `ConductorRecords`, `VaultKeys` and `RigProviders`.

## Contracts

Provides `POST /v1/calls` of the [signed request](../../contracts/internal/signed-request.openapi.json)
contract: `{request, body}` answers `200 {status, body}` or `502 {error}` when nothing was sent.
Provides the [outbound requests](../../contracts/internal/outbound.openapi.json) contract, for
`conductor`: `POST /v1/oidc/provider` takes `{issuer, kid?}` and answers
`200 {authorization_endpoint, key_set}`; `POST /v1/oidc/token` takes `{project_id, issuer,
client_id, code, verifier, redirect_uri}` and answers `200 {response}`, the provider's token
response. An issuer `egress` is not configured for is `404`, a project with no client secret for
the provider `409`, the provider refusing the code exchange `422`, and a provider that cannot be
reached or believed `502`; a request outside the contract is `400`, or `413` over 16 KiB.
`POST /v1/models/calls` takes a `ModelCallRequest` and answers `200` with
`application/x-ndjson`, one line each: `{"text": {"text"}}`, `{"choice": {"id", "tool",
"input"}}`, then `{"end": {"entry_id"}}` or `{"failed": {"code", "retry_after"?}}`. A kind with no
address is `404`, a call `conductor` refuses to record `409`, `conductor` out of reach `502`, a
request outside the contract `400`, and one over 8 MiB `413`; in every one of those, nothing was
sent.
Consumes the [record before sending](../../contracts/internal/record.openapi.json) and
[credential](../../contracts/internal/credential.openapi.json) APIs; it asks `vault` with
`purpose: "connector"` for a call, `purpose: "oidc-client"` for a code exchange and
`purpose: "model"` for a model call. It consumes each model provider's own API, Anthropic's
Messages and OpenAI's Responses, through rig. Requests are not
signed yet, so `egress` does not check who issued them.

The module `api` builds both documents from their routes' own declarations (utoipa and
utoipa-axum), with the wire types taken from `crates/protocol`; its tests fail when a document
differs byte for byte from its committed file, or when a served route answers a status or body the
document does not declare, against local fakes of `conductor`, `vault`, a connector and an OIDC
provider served in-process, and, for model calls, through real rig to the test model provider
(`tools/model`) served in-process. A line of the ndjson answer is checked against its schema one
by one.

## Sensitive zones

External calls, credentials and identity, whose attack lists are `security/external-calls.md`,
`security/credentials.md` and `security/identity.md` in the system's direction repository. Each
attack the OIDC requests defend (unknown key ids forcing key-set fetches, a discovery document
pointing at another origin or naming another issuer, a key-set address used to reach another host,
and the client secret leaving `egress`) has its own test in `src/api/tests/attacks.rs`. Each attack
the model calls defend (two providers of one kind each sent with its own key, a kind changed under
the same name sending nothing with the old key, the key echoed in any form even split, a model call
and a connector call each asking only for its own credential, an answer that never ends or goes
silent, and a model id carrying a path) has its own test in `src/api/tests/model_attacks.rs`.

Accepted risk: rig keeps the key as a plain `String` for the call, which is not wiped when
dropped, so the key stays in freed memory after the call until something overwrites it; rig's
client is built for the call and dropped with it. Whoever dumps egress's memory may find the keys
of recent calls; that same attacker already reads every connector credential egress holds the same
way.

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

```mermaid
sequenceDiagram
  participant H as oidc http adapter
  participant O as Oidc
  participant K as kept provider
  participant P as ProviderLinks
  H->>O: provider(issuer, kid)
  alt issuer not configured
    O-->>H: 404
  end
  O->>K: fresh, and holds kid?
  alt kept and fresh, holding kid, or asked less than a minute ago
    K-->>O: the kept endpoints and key set
  else nothing fresh, asked less than a minute ago
    O-->>H: 502
  else ask the provider
    O->>P: discovery document at the base URL
    O->>O: issuer equal, every endpoint at the issuer's origin, or 502
    O->>P: key set at its path under the base URL
    O->>K: keep them, 5 minutes
  end
  O-->>H: authorization endpoint and key set, 200
```

```mermaid
sequenceDiagram
  participant H as oidc http adapter
  participant O as Oidc
  participant V as VaultSecrets
  participant P as ProviderLinks
  H->>O: exchange(project, issuer, client id, code, verifier, redirect URI)
  O->>O: the provider's endpoints, as above
  O->>V: the client secret, purpose oidc-client
  alt vault has none
    O-->>H: 409
  end
  O->>P: authorization-code grant, form-encoded, Basic or in the form, at the token path under the base URL
  alt the provider refuses
    O-->>H: 422
  else the response holds the secret, or cannot be read
    O-->>H: 502
  else
    O-->>H: the provider's token response, 200
  end
```

```mermaid
sequenceDiagram
  participant H as models http adapter
  participant M as CallModel
  participant C as ConductorRecords
  participant V as VaultKeys
  participant R as RigProviders
  H->>M: the model call, at most 8 MiB, read at the edge
  alt no address for its kind
    M-->>H: 404, nothing sent
  end
  M->>C: record it, with its fingerprint
  alt refused
    M-->>H: 409, nothing sent
  end
  M-->>H: 200, the lines as they come
  M->>V: the key, purpose model, name and kind
  alt vault has none
    M->>C: outcome, key_refused
    M-->>H: failed, key_refused
  end
  M->>R: stream the call, within its limits
  R-->>M: text and whole tool choices, then usage and finish
  M-->>H: text and choice lines, the key struck
  M->>C: outcome, the answer or its failure
  M-->>H: end with the entry, or failed with its code
```
