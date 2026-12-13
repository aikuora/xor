# link

The HTTP client a unit uses to call another `Xor` unit, `egress` a connector's external system, and
`cli` a platform or GitHub: each client reaches one base URL, which the operator configures for a
unit, and nothing else. It serves flow 1, the governed write, and flow 2, deploying a project.

## How it works

```mermaid
flowchart LR
  unit["a unit: sandbox or egress"]
  link["link: one base URL, nothing else"]
  base["the configured base URL"]
  unit -- "a path and a body" --> link
  link -- "HTTP with JSON" --> base
```

**link** owns nothing. `Link::new` takes the base URL and refuses anything but `http` or `https`.
It speaks plain HTTP unless built with its `tls` feature, which only `cli` turns on: then it speaks
HTTPS with rustls on the aws-lc-rs provider, with post-quantum key exchange, trusting the operating
system's certificate store, set on each client so nothing is installed for the whole process. A
build of the whole workspace, as the tests are, unifies features, so the units' tests build with
`tls` while their images do not.
`Link::url` refuses any path that leads outside the base: another host or scheme, `//`, a `..`
in any spelling that climbs out of the base's path, or a path outside it. Under a base with no
path, such as `http://notes:8080`, every path of that host is below it, so `link` does not limit
the paths a caller sends. A client follows no redirect, uses no proxy, gives
up after 30 seconds and refuses any answer over its limit (1 MiB unless `with_answer_limit` says
otherwise). Interface: `Link`, `Outgoing`, `Answer`, `ClientError`. `deny.toml` names the few crates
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
  U->>L: send(method, path, bearer, body)
  L->>L: url(path): below the base, or refused
  L->>B: the request, with no redirect or proxy
  B-->>L: the answer
  L-->>U: status and body, or TooLarge over the limit
```
