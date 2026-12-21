# model

The test model provider. It answers as Anthropic's Messages API and OpenAI's Responses API, the
way rig 0.47.2 reads them, with what each test scripts, and keeps every request it receives. It is
test support for `egress` and for whoever runs the platform against it. It is no unit and is never
deployed outside the local run and the tests: the root `Dockerfile` builds it as the target `model`,
in a cargo build of its own that no unit's image copies, and the local run
(`deploy/local/compose.yaml`) starts it as the service `model`, which `egress` sends every model
call to, and publishes its control port, which `moon run local:ports` prints as `model`.

## How it works

```mermaid
flowchart LR
  test["a test"]
  egress["egress, through rig"]
  control["control port: /script, /release, /requests, /ready"]
  provider["provider port: /v1/messages, .../responses"]
  models["Models: each model's answers, requests and held answers"]
  test -- "scripts, releases, reads" --> control
  egress -- "a model call, as each kind" --> provider
  control --> models
  provider --> models
```

The program listens on two ports, both plain HTTP: the provider port on `MODEL_PROVIDER_ADDRESS`
(`0.0.0.0:8080` by default) and the control port on `MODEL_CONTROL_ADDRESS` (`0.0.0.0:8081`). It
prints `listening provider=<address> control=<address>`, then `ready`. Point `egress` at it with
`XOR_EGRESS_MODEL_PROVIDERS={"anthropic": "http://<host>:8080", "openai": "http://<host>:8080/v1"}`.
A test in the same process calls `start`, which serves both on free ports of the loopback and
gives their addresses and the `Models` it keeps.

The provider port writes HTTP/1.1 by hand, one request per connection, so an answer can stop at
any byte. `POST /v1/messages` is the `anthropic` kind and any path ending in `/responses` the
`openai` kind; the model is the one the body names. Each answer streams as server-sent events, one
event per piece: reasoning first, then text, then each tool choice whole, then the usage and why it
ended. Anthropic's usage carries the input tokens less those the cache read or wrote, as Anthropic
sends them, so rig adding them back gives the scripted input; a counter that is not scripted is not
sent. Only the control port answers `GET /ready`; the provider port answers it `404`.

With nothing scripted for a model, a request is answered from its last message: `add a note <text>`
chooses `add_note` with `{"text": "<text>"}`, `list my notes` chooses `list_notes` with `{}`, a
tool's result is answered with that result's text, and anything else with `ok`.

## Control interface

- `POST /script` with `{"model", "answers": [...], "wait"?}` queues the answers, one per request to
  that model, after any already queued, and answers `204`. With `"wait": true`, from then on a
  request with nothing queued waits for the next script instead of the answer its text asks for.
  A script with any member it does not know, here or in an answer, is refused with `422`, naming
  it.
- `POST /release?model=<model>` releases the answer that model holds: `204`, or `404` when it holds
  none.
- `GET /requests?model=<model>` gives what that model was asked, in order, each
  `{"method", "path", "headers": [[name, value], ...], "body"}`, header names in lowercase; `[]` for
  nothing. Without a model, `400`.
- `GET /ready` answers `200 ready`.

An answer's members, each optional:

| Member | What it does |
|---|---|
| `text` | The pieces of text, one event each. |
| `reasoning` | The pieces of reasoning, one event each, before the text. |
| `choices` | `[{"tool", "input"}]`, the tools chosen, after the text, each with the id `call_<index>`. |
| `usage` | `{input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, reasoning_tokens}`, each sent only when present. |
| `fail` | A status from 400 to 599, answered with that provider's own error body, or `"input_too_long"`, answered as the provider answers an input longer than the model reads. |
| `retry_after` | The seconds a failure asks to wait, sent as its `Retry-After` header. |
| `max_tokens` | `true` ends the answer at the model's output limit: Anthropic's `stop_reason` `max_tokens`, or Responses' `response.incomplete` for `max_output_tokens`. |
| `drop` | Closes the connection after the pieces, without ending the body, or before the first byte when there are none. |
| `hold` | Sends nothing until released. |
| `hold_after` | Sends that many pieces, reasoning first, and holds the rest until released. |
| `raw` | Bytes sent as they are instead of the pieces, in no event of the dialect. |
| `repeat` | How many times `raw` is sent; once when absent. |

## Contracts

None of its own. It speaks Anthropic's Messages API and OpenAI's Responses API as rig reads them,
and its control interface is the one above.

## Use cases

```mermaid
sequenceDiagram
  participant T as test
  participant C as control port
  participant E as egress
  participant P as provider port
  T->>C: POST /script {model, answers}
  E->>P: a model call
  P->>P: record it, take the next answer, or the one its text asks for
  P-->>E: the answer, streamed, held, dropped or failed as scripted
  T->>C: POST /release?model= when it holds
  T->>C: GET /requests?model=
  C-->>T: what the model was asked
```
