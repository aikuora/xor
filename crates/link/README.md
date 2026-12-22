# link

The HTTP client a unit uses to call another `Xor` unit, `egress` a connector's external system, an
OIDC provider or a model provider, and `cli` a platform or GitHub: each client reaches one base URL, which the
operator configures for a unit, and nothing else. It serves flow 1, the governed write, flow 2,
deploying a project, and flow 3, where `egress` reaches a project's OIDC providers.

## How it works

```mermaid
flowchart LR
  unit["a unit: sandbox or egress"]
  link["link: one base URL, nothing else"]
  base["the configured base URL"]
  unit -- "a path and a body" --> link
  link -- "HTTP with JSON, or a form" --> base
```

**link** owns nothing. `Link::new` takes the base URL and refuses anything but `http` or `https`.
It speaks plain HTTP unless built with its `tls` feature, which `cli` and `egress` turn on: then it speaks
HTTPS with rustls on the aws-lc-rs provider, with post-quantum key exchange, trusting the operating
system's certificate store, set on each client so nothing is installed for the whole process. A
build of the whole workspace, as the tests are, unifies features, so the units' tests build with
`tls` while the images of the units other than `egress` do not.
`Link::url` refuses any path that leads outside the base: another host or scheme, `//`, a `..`
in any spelling that climbs out of the base's path, or a path outside it. Under a base with no
path, such as `http://notes:8080`, every path of that host is below it, so `link` does not limit
the paths a caller sends. `send` sends an `Outgoing`: a method, a path, an
optional bearer credential and an optional JSON body; `send_idempotent` sends one with an
`Idempotency-Key` header too, as `egress` names a run's call by its step. `put` puts bytes that are not JSON as the
media type the caller names, as `sandbox` sends a component. `post_form` posts form fields as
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
`StreamRequest`, `StreamLimits`, `Streamed`. `deny.toml` names the few crates
that may wrap an HTTP client, `link` among them.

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
