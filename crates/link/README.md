# link

The HTTP client a unit uses to call another `Xor` unit, `egress` a connector's external system, an
OIDC provider or a model provider, and `cli` a platform or GitHub: each client reaches one base URL, which the
operator configures for a unit, and nothing else; and the one TLS listener every server unit
serves its API with. It serves flow 1, the governed write, flow 2,
deploying a project, and flow 3, where `egress` reaches a project's OIDC providers.

## How it works

```mermaid
flowchart LR
  unit["a unit: sandbox or egress"]
  link["link: one base URL, nothing else"]
  base["the configured base URL"]
  server["a server unit: conductor, egress or vault"]
  listener["TlsListener: TLS 1.3, each handshake in its own task"]
  unit -- "a path and a body" --> link
  link -- "HTTP with JSON, or a form; to a unit over TLS 1.3, trusting only the authority" --> base
  listener -- "finished connections only" --> server
```

**link** owns nothing. `Link::new` takes the base URL and refuses anything but `http` or `https`.
It speaks plain HTTP unless built with its `tls` feature, which `cli` and every unit turn on: then it speaks
HTTPS with rustls on the aws-lc-rs provider, with post-quantum key exchange, trusting the operating
system's certificate store, set on each client so nothing is installed for the whole process;
`cli` and `egress` reach the systems outside the platform so. A unit reaches another with
`Link::internal` instead, built with `tls`: it takes the base URL and the installation's
`Authority`, read once at start from its PEM file (`Authority::read`), and trusts only that
authority, never the system's roots, so a certificate a public authority issued for a unit's name
does not stand in for the unit; it speaks TLS 1.3 alone and checks that the certificate names the
base URL's host. It refuses an `http` base (`NotInternal`) anywhere but on the loopback
(`localhost`, `127.0.0.0/8`, `::1`, as `on_loopback` says), where only the tests' in-process
fakes listen. A unit builds each such client once at start and clones it into every adapter
that reaches that unit, so all of them share one pool of connections and their TLS sessions.
With its `serve` feature, which `conductor`, `egress` and `vault` turn on, `link` gives the
listener they serve with: `Identity::read` reads a server's certificate chain and its PKCS#8 key
from their PEM files once at start, refusing a file without one or a key that is not the
certificate's (`ServeError`), and `TlsListener` wraps a TCP listener as axum's `Listener`. It
speaks TLS 1.3 alone, so a client in plain HTTP or TLS 1.2 gets no answer, and runs each
connection's handshake in a task of its own, dropped once `HANDSHAKE_LIMIT` (10 seconds) passes,
so a client that stalls its handshake holds up no other connection: axum gets only the
connections whose handshake finished. `deny.toml` lets no crate but `link` use tokio-rustls
directly, apart from the HTTP crates that wrap it.
`Link::url` refuses any path that leads outside the base: another host or scheme, `//`, a `..`
in any spelling that climbs out of the base's path, or a path outside it. Under a base with no
path, such as `http://notes:8080`, every path of that host is below it, so `link` does not limit
the paths a caller sends. `send` sends an `Outgoing`: a method, a path, an
optional bearer credential and an optional JSON body; `send_idempotent` sends one with an
`Idempotency-Key` header too, as `egress` names a run's call by its step. `put` puts bytes that are not JSON as the
media type the caller names, as `sandbox` sends a component. `with_key` gives a client the key of
the pair of units it calls with, sent as the bearer credential of every request that names none of
its own, streamed or put ones too; the client never prints it. `post_form` posts form fields as
`application/x-www-form-urlencoded` with an optional HTTP Basic pair (`Basic`), as an OAuth token
endpoint takes a grant: `link` form-encodes the client's id and secret, then sends them as the
Basic pair of RFC 7617, as RFC 6749 section 2.3.1 says, so the caller hands them over as they are.
A client follows no redirect, uses no proxy, gives up after 30 seconds and refuses any answer over
its limit (1 MiB unless `with_answer_limit` says otherwise), whichever way it sends. `Url` is the
URL type `link` parses with, re-exported so a unit reads addresses as `link` reaches them.
`send_streaming` sends a `StreamRequest` (a method, a path, its headers and a body) and gives a
`Streamed`: the status and headers, then each piece of the body as it arrives, within its
`StreamLimits`: at most `bytes` in all (`TooLarge`), `total` from sending (`TooSlow`) and
`silence` with nothing new, before the head or between two pieces (`Silent`); each limit is the
caller's, so its tests give short ones. `path_of` gives the path and query of an address below the
base, the one way to turn a full address a library builds back into a path `link` sends. `HeaderMap`
is re-exported so a caller builds headers as `link` sends them.
Interface: `Link`, `Outgoing`, `Basic`, `Answer`, `ClientError`, `Url`, `HeaderMap`,
`StreamRequest`, `StreamLimits`, `Streamed`, `on_loopback`; with `tls`, `Authority` and
`Link::internal`; with `serve`, `Identity`, `TlsListener`, `ServeError` and `HANDSHAKE_LIMIT`.
`deny.toml` names the few crates that may wrap an HTTP client, `link` among them.

## Contracts

None of its own: it carries the contracts of the units that use it.

## Sensitive zones

External calls, whose attack list is `security/external-calls.md` in the system's direction
repository.

## Use cases

```mermaid
sequenceDiagram
  participant U as a unit
  participant L as Link
  participant B as base URL
  U->>L: send(method, path, bearer, JSON body), post_form(path, fields, Basic pair), or send_streaming(request, limits)
  L->>L: url(path): below the base, or refused
  L->>B: the request, with no redirect or proxy
  B-->>L: the answer
  L-->>U: status and body, or TooLarge over the limit, and streamed each piece, or TooLarge, TooSlow or Silent
```
