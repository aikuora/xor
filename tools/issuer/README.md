# issuer

The test issuer. It is an OIDC provider that stands in for the team issuer, which signs in the
builder's team for the projects it governs: it signs in, with no password, the person a sign-in's
`login_hint` names, as a test sets them, and its ID tokens carry the role claim `xor_project_admin`,
the projects that person governs. Its token endpoint takes no client secret, only a client
assertion signed by the engine's own key. It is test support for `conductor`'s team projects and
for whoever runs the platform against it. It is no unit and is never deployed outside the local run
and the tests: the root `Dockerfile` builds it as the target `issuer`, in a cargo build of its own
that no unit's image copies, and the local run (`deploy/local/compose.yaml`) starts it as the
service `issuer`, which `conductor` is configured with as its team issuer and `egress` reaches at
its name, and publishes its provider port on a port `deploy/local/run.sh` keeps, like Dex's, and its
control port, which `moon run local:ports` prints as `team-issuer` and `team-issuer-control`.

## How it works

```mermaid
flowchart LR
  test["a test"]
  browser["a browser"]
  egress["egress, for conductor"]
  control["control port: PUT /people/{subject}, /ready"]
  provider["provider port: discovery, /keys, /authorize, /token"]
  people["People: each person's projects, whether disabled, codes"]
  test -- "sets a person" --> control
  browser -- "a sign-in, by login_hint" --> provider
  egress -- "discovery, the key set, a code with the engine's assertion" --> provider
  control --> people
  provider --> people
```

The program listens on two ports, both plain HTTP: the provider port on `ISSUER_PROVIDER_ADDRESS`
(`0.0.0.0:8080` by default) and the control port on `ISSUER_CONTROL_ADDRESS` (`0.0.0.0:8081`). It
is the issuer `ISSUER_URL`, an http or https origin with no path, which its discovery document and
ID tokens name; the engine's client id there is `ISSUER_CLIENT_ID`, and the engine's public key is
in the file `ISSUER_ENGINE_KEY_FILE`, one line, the `SubjectPublicKeyInfo` of an Ed25519 key in
base64, as `tools/keys` writes `engine-public-key`. A missing or invalid setting stops it before it
listens. It prints the issuer and where it listens, then `ready`.

It makes one RSA 2048 key at each start, with rcgen, and never writes it, so a restart rotates it:
jsonwebtoken, which reads no PEM in this workspace, signs RS256 with a PKCS#1 key, which the issuer
reads out of rcgen's PKCS#8 one, its last element, an OCTET STRING. The key set holds that one key,
named by its RFC 7638 thumbprint.

- `GET /.well-known/openid-configuration` names the authorization endpoint `<issuer>/authorize`,
  the token endpoint `<issuer>/token` and the key set `<issuer>/keys`, the code flow only, RS256 ID
  tokens, S256 PKCE, and `private_key_jwt` with EdDSA as the only client authentication.
- `GET /keys` answers the key set.
- `GET /authorize` takes the engine's client id, an http or https redirect address, the code flow
  and an S256 PKCE challenge. It signs in the person `login_hint` names and sends the browser back
  to the redirect address with a code, for 60 seconds and one trade, and the request's `state`;
  someone unknown or disabled goes back with `error=access_denied`, a request without S256 with
  `error=invalid_request`, and an unknown client or a redirect address that is not one goes nowhere,
  `400`. A person authenticates again, with a new `auth_time`, at their first sign-in and whenever
  a request has `prompt=login` or `max_age=0`.
- `POST /token` trades a code once, for the redirect address it was given for and the verifier of
  its challenge, only with the engine's client assertion (RFC 7523): EdDSA, verified with the
  engine's public key, with the client id as `iss` and `sub`, `<issuer>/token` as `aud`, an
  expiry not past and at most 5 minutes off, and a `jti` it has not taken before. A client secret,
  an `Authorization` header or any other client is `401` `invalid_client`; a code that is spent,
  expired or traded with another address or verifier, or whose person is disabled since, is `400`
  `invalid_grant`. It answers an opaque access token and an ID token, RS256 with its key's id,
  with `iss`, `sub`, the client id as `aud` and `azp`, the sign-in's `nonce`, `auth_time`, `iat`,
  `exp` 5 minutes later, and `xor_project_admin`, the person's projects; never a refresh token.

## Control interface

- `PUT /people/{subject}` with `{"projects": [...], "disabled"?}` sets the person: the projects
  their role claim names, at most 1,024, past the 256 `conductor` reads, and whether they are
  disabled, `false` when absent; `204`. A subject of 1 to 255 characters, `400` otherwise; a body
  with any other member, or more projects, `422`, naming what is wrong. A disabled person is signed
  in no more, and a code given before trades for nothing.
- `GET /ready` answers `200 ready`.

## Use

In the local run, set a person on the control port `sh deploy/local/run.sh ports` prints as
`team-issuer-control`, then sign them in to a team project through `conductor`'s `authorize`, with
their subject as `login_hint`:

```sh
control=$(sh deploy/local/run.sh ports | sed -n 's/^team-issuer-control=//p')
curl -X PUT "http://127.0.0.1:$control/people/ada" \
  -H 'content-type: application/json' -d '{"projects": ["<project id>"]}'
```
