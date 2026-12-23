# egress

The only way out of the platform. It sends a run's call to its external system with the
connector's credential, built only from the call as `conductor` recorded it, only after it
recorded the call, and strikes the credential from
what it answers, in every form an external system may echo it: raw (also in JSON that escapes `/`), base64 (also inside a Basic
pair), percent-encoded or form-encoded, as in an error address. It serves flow 1, the governed
write. It also reaches the OIDC providers a project trusts for `conductor`, which signs project admins
in with them in flow 3: each provider's key set, with its authorization and token endpoints when a
project admin may sign in through it, and the exchange of an authorization code with the project's
client secret, which never leaves `egress`, or with the client assertion `conductor` signed in its
place. And it sends an
agent session's model call to its model provider through rig, only after `conductor` recorded it,
with the key `vault` opens for that provider, and streams the answer back line by line with the key
struck from every line.

## How it works

`egress` listens on `XOR_EGRESS_ADDRESS` (`0.0.0.0:8080` by default), over TLS 1.3 with `link`'s
listener, with the certificate and key in the files `XOR_EGRESS_TLS_CERT_FILE` and
`XOR_EGRESS_TLS_KEY_FILE`, read once at start. It reaches `conductor`'s internal listener at
`XOR_EGRESS_CONDUCTOR_URL` with the key of its pair with `conductor`, in the file
`XOR_EGRESS_CONDUCTOR_KEY_FILE`, and `vault` at `XOR_EGRESS_VAULT_URL` with the service key in the
file `XOR_EGRESS_VAULT_KEY_FILE`, each as its bearer credential: both `https` URLs (`http` only on
the loopback, where the tests' fakes listen), each reached with one client of `link`'s, built at
start, that trusts only the installation's authority in the file `XOR_EGRESS_CA_FILE`, never the
system's roots. It checks each request `conductor` signed with the one or two public keys in the
file `XOR_EGRESS_REQUEST_KEYS_FILE`, within the request's 120 seconds and 30 of leeway. It reaches each
connector's external system at its base URL in `XOR_EGRESS_CONNECTORS`, a JSON object of connector
names to base URLs, and each trusted OIDC provider at its base URL in `XOR_EGRESS_PROVIDERS`, a JSON
object of issuers to base URLs, such as `{"http://localhost:5556/dex": "http://dex:5556"}`, or, for
an issuer whose key set is at another origin, to `{"base", "keys"}`, where `keys` is that origin,
reached there directly, such as `{"https://accounts.google.com": {"base":
"https://accounts.google.com", "keys": "https://www.googleapis.com"}}`.
`XOR_EGRESS_PROVIDERS` may be absent or empty, for a platform with no provider; each issuer and each
base must be an http or https URL, an issuer has no query or fragment, and a `keys` is an http or
https origin, with no user, path, query or fragment. Each kind of model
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
reaches connectors' external systems, OIDC providers and model providers over HTTPS, verified
against the system's certificate authorities, which its image alone carries.

```mermaid
flowchart LR
  conductor_in["conductor"]
  sandbox["sandbox"]
  http["calls http adapter: POST /v1/calls"]
  calls["calls: send_call"]
  oidc_http["oidc http adapter: POST /v1/oidc/provider, POST /v1/oidc/token"]
  oidc["oidc: provider, exchange"]
  conductor["conductor adapter: record before sending, then the call's outcome"]
  vault["vault adapters: the connector's credential, the client secret"]
  external["connectors adapter: the external systems"]
  providers["providers adapter: each provider at its configured base URL, a key set at its configured origin"]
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
  calls -- "4. outcome" --> conductor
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

**calls** owns nothing persistent. A call's request is one `conductor` signed for one call of a
run, naming its project, its step, its sequence within the run, and its endpoint by its method and
path, never its facts. `send_call` first checks it, as `protocol`'s `RequestCheckers` do, as one
signed for a connector call within its time, and refuses any other with `403`, nothing recorded,
opened or sent. It then reads the tool's body with `protocol`'s `canonical`, the rules `conductor`
reads it by, and refuses one that is not facts each written one way with `409`, nothing recorded,
opened or sent: not a JSON object, a key given twice, a number not in its shortest form or an
integer beyond 2^53 - 1 in magnitude. It passes the request and the body unchanged to the record,
which checks both against the run's step and answers the call as it recorded it: the endpoint's
method and path, and the step's facts in canonical form. The call that leaves is built from that
answer alone, with no body when the facts are empty (`leaving`), once the tool's body holds exactly
those facts; any other fact or value, or a field beside them, a header's name among them, since a
tool's call has no headers of its own, sends nothing (`409`). `send_call` then opens the
credential of its connector, and sends the call with the headers egress writes itself:
`Authorization: Bearer <credential>`, `Idempotency-Key: <step id>`, and the `Host` and
`Content-Length` `link` writes from the connector's address and the body; no header of the request
`sandbox` sent egress goes on. It replaces every occurrence of the credential in the answer's body
with `[credential]`. If `conductor` refuses the call or cannot be asked, nothing is sent. The call's outcome then goes to `conductor`, which
keeps it as its step's answer: the answer with the credential struck, or uncertain when the
external system gave none within `link`'s call time limit; the run gets the answer only once
`conductor` took it, and `502` otherwise, so a run never acts on an answer its replay would not
get back. A `Secret` never prints itself in a debug form. Interface: `router`,
`Ports`, `EgressPorts`, and the adapters `ConductorRecorder`, `VaultCredentials` and `Connectors`.

**oidc** owns, in memory only, what it keeps of each provider. It reaches a provider only at the
base URL configured for its issuer: it reads the discovery document at `<base URL><issuer's
path>/.well-known/openid-configuration`, believes it only when its `issuer` is exactly the
configured issuer and its `authorization_endpoint`, `token_endpoint` and `jwks_uri` each have the
issuer's origin (scheme, host and port), and then reaches the key set and the token endpoint at
their path under the base URL, never at the address the document gives. For an issuer configured
with `keys`, it believes the discovery document when its `issuer` is exactly the configured issuer
and its `jwks_uri` has the `keys` origin, whatever origins its other endpoints have, and fetches the
key set at the `jwks_uri`'s path at that origin, never at another address. Such a provider is
believed only for its key set: `provider` answers no authorization or token endpoint for it, and `exchange`
refuses it before asking `vault`, so no project admin signs in through it and no client secret
reaches its token endpoint. It keeps a provider's endpoints and key set 5 minutes per issuer, so a
key the provider removed is answered for at most 5 minutes; asked with a key id the kept set lacks,
it asks the provider again only when it last asked at least a minute ago, and otherwise answers the
kept set; a provider that failed is asked again only after a minute too, and a set older than 5
minutes is never answered. One request at a time asks a given provider. Every address, each
configured issuer, base URL and key set origin and each endpoint a discovery document names, is
read at the edge with `link`'s `Url` (http or https only, an issuer or base without a query or
fragment, and a key set origin with no path either), so the domain compares origins without
parsing. The domain reads no
clock: the time comes through the `Clock` port, a monotonic clock in `SystemClock` and a clock the
tests move by hand. A code exchange that carries a client assertion posts the authorization-code
grant with `client_id`, `client_assertion_type`
(`urn:ietf:params:oauth:client-assertion-type:jwt-bearer`) and the assertion in the form, as
`private_key_jwt` (RFC 7523), with no secret and no `Authorization`, and asks `vault` nothing; the
team issuer is exchanged with so. Any other code exchange opens the project's client secret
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
`Reach` (where the operator has one issuer reached),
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
contract: `{request, body}`, at most 146 KiB (`CALL_MAX_BYTES`), room for a body of 64 KiB escaped
its longest beside its longest request, answers `200 {status, body}`, `403 {error}` when the
request is not one `conductor` signed for a connector call within its time, `409 {error}` when the
body is not facts each written one way, and nothing was recorded or sent, or not exactly the facts
`conductor` recorded, and nothing was sent, `413 {error}` over 146 KiB, with nothing recorded or
sent, or `502 {error}` when the run gets no answer: nothing was sent, as the call was not recorded
or its connector has no credential; whether it was sent is
uncertain, as no answer came, and it is recorded so; or it was answered and `conductor` did not
take the answer.
Provides the [outbound requests](../../contracts/internal/outbound.openapi.json) contract, only
for `conductor`, with the key of its pair with `egress` as its bearer credential (`conductor`),
read from the file `XOR_EGRESS_OUTBOUND_KEY_FILE`, which `egress` keeps only as its SHA-256,
computed with `sha2`. Each outbound request answers `401`, before anything of it is read, without
a key or with one that is no pair's, and `403` with the key of another of `egress`'s pairs, its own
to `conductor` or to `vault`; `egress` refuses to start when that file holds one of those.
`POST /v1/calls` takes no caller key: its request is its authority.
`POST /v1/oidc/provider` takes `{issuer, kid?}` and answers
`200 {authorization_endpoint?, token_endpoint?, key_set}`, with `authorization_endpoint` and
`token_endpoint`, as the discovery document names them, only for a provider a project admin may
sign in through, and only `key_set` for one configured with `keys`;
`POST /v1/oidc/token` takes `{project_id, issuer, client_id, code, verifier, redirect_uri,
client_assertion?}` and
answers `200 {response}`, the provider's token response. An issuer `egress` is not configured for
is `404`, a project with no client secret for the provider `409`, the provider refusing the code
exchange `422`, and a provider that cannot be reached or believed, or, for a code exchange, one
believed only for its key set, `502`; a request outside the contract is `400`, or `413` over 16 KiB.
`POST /v1/models/calls` takes a `ModelCallRequest` and answers `200` with
`application/x-ndjson`, one line each: `{"text": {"text"}}`, `{"choice": {"id", "tool",
"input"}}`, then `{"end": {"entry_id"}}` or `{"failed": {"code", "retry_after"?}}`. A kind with no
address is `404`, a call `conductor` refuses to record `409`, `conductor` out of reach `502`, a
request outside the contract `400`, and one over 8 MiB `413`; in every one of those, nothing was
sent.
Consumes the [record before sending](../../contracts/internal/record.openapi.json), its outcome
route for each connector call's too, and
[credential](../../contracts/internal/credential.openapi.json) APIs; it asks `vault` with
`purpose: "connector"` for a call, `purpose: "oidc-client"` for a code exchange and
`purpose: "model"` for a model call. It consumes each model provider's own API, Anthropic's
Messages and OpenAI's Responses, through rig. It checks each request before anything else, as
one `conductor` signed with a key whose public half `XOR_EGRESS_REQUEST_KEYS_FILE` holds, for the
route's purpose and within its time.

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
attack a run's call defends (a fact other than the approved one or written another way, the
approved fact beside another value elsewhere, a header the tool tries to set or `sandbox` sends,
and the credential echoed back in the answer) has its own test in `src/api/tests/call_attacks.rs`,
against a fake `conductor` that records every call as the approved one and a fake external system
that keeps whatever reaches it, and in `src/calls/domain/leaving.rs`. A request `conductor` did not
sign for a connector call within its time sends nothing (`src/api/tests.rs` and
`src/calls/application/tests.rs`).
Each
attack the OIDC requests defend (unknown key ids forcing key-set fetches, a key the provider
removed kept in use past 5 minutes, a discovery document pointing at another origin or naming
another issuer, a key-set address used to reach another host or at another origin than the one
configured for it, a code exchanged with a provider believed only for its key set, and the client
secret leaving `egress`) has its own test in `src/api/tests/attacks.rs`, against fakes that include
a provider shaped as Google, its key set at another origin. Each attack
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
  A->>A: its request signed by conductor for a connector call, or 403, and its body facts each written one way, or 409, nothing recorded or sent
  A->>C: record it, its request and its body as they came
  alt refused or no answer
    A-->>H: not recorded, 502, nothing sent
  else 201, the call as recorded: method, path and facts
    A->>A: its body exactly the recorded facts, or 409, nothing sent
    A->>V: the connector's credential
    A->>X: the recorded method and path below the base URL, the recorded facts, the credential and the step as idempotency key
    alt no answer
      A->>C: the call's outcome, uncertain
      A-->>H: 502
    else answered
      X-->>A: status and body
      A->>C: the call's outcome, the answer with the credential struck
      A-->>H: the answer with the credential struck, 200, or 502 when conductor did not take it
    end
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
    O->>O: issuer equal, and every endpoint at the issuer's origin, or with keys the key set at that origin, or 502
    O->>P: key set at its path under the base URL, or with keys at that origin
    O->>K: keep them, 5 minutes
  end
  O-->>H: key set, with the authorization and token endpoints unless configured with keys, 200
```

```mermaid
sequenceDiagram
  participant H as oidc http adapter
  participant O as Oidc
  participant V as VaultSecrets
  participant P as ProviderLinks
  H->>O: exchange(project, issuer, client id, code, verifier, redirect URI, assertion?)
  O->>O: the provider's endpoints, as above
  alt believed only for its key set
    O-->>H: 502
  end
  alt with a client assertion
    O->>P: authorization-code grant with the client id and the assertion, at the token path under the base URL
  else
    O->>V: the client secret, purpose oidc-client
    alt vault has none
      O-->>H: 409
    end
    O->>P: authorization-code grant, form-encoded, Basic or in the form, at the token path under the base URL
  end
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
