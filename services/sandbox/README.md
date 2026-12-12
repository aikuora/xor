# sandbox

The isolated runner: it asks `conductor` for its project's next run, runs the tool's WebAssembly
component in a fresh instance whose only way out is its run's one call through `egress`, and
reports how the run ended. It accepts no connection. It serves flow 1, the governed write.

## How it works

`sandbox` runs the work of one project, `XOR_SANDBOX_PROJECT_ID`. It asks `conductor`'s internal
listener (`XOR_SANDBOX_CONDUCTOR_URL`) for work, waits `XOR_SANDBOX_POLL_MILLIS` (100 by default)
when there is none, and sends a run's call to `egress` (`XOR_SANDBOX_EGRESS_URL`). Tools are
`<tool>.wasm` components in the folder `XOR_SANDBOX_TOOLS`. It refuses to start when any setting is
missing or invalid.

```mermaid
flowchart LR
  loop["main: asks for work, waits when there is none"]
  runs["runs: run_work"]
  conductor["conductor adapter: work and results"]
  component["component adapter: Wasmtime, no WASI"]
  host["host adapter: the connector import"]
  egress["egress adapter: the run's call"]
  loop --> runs
  runs -- "next run, its result" --> conductor
  runs -- "run the tool" --> component
  component -- "a fresh store per run" --> host
  host -- "only the run's method and path" --> egress
```

**runs** owns nothing persistent. A run's tool is compiled once and cached, and each run gets a
fresh Wasmtime store with no WASI: the component imports only `xor:tool/connector`, so it reaches no
clock, randomness, file, network or environment. The connector import refuses any method or path
other than the run's request and sends the rest to `egress`. A tool that cannot be loaded, traps, or
returns more than 65,536 characters fails its run, and its result is reported to `conductor`; if that report fails, the run stays
`running` and the error is dropped, since no unit emits telemetry yet. `startup_micros`
measures from asking for the tool to entering its export, compiling or taking it from the cache and
instantiating it. Interface: `run_work`, `Ports`, and the adapters `ConductorWork`,
`ComponentRuntime` and `EgressGate`.

## Contracts

Implements the host side of the [tool interface](../../contracts/external/tool.wit), bound with
`wasmtime::component::bindgen!`, so a mismatch fails its build. Consumes the
[work](../../contracts/internal/work.openapi.json) API and `egress`'s `POST /v1/calls` of the
[signed request](../../contracts/internal/signed-request.openapi.json) contract.

## Sensitive zones

Code isolation, whose attack list is `security/code-isolation.md` in the system's direction
repository. A tool has no time or memory limit yet.

## Use cases

```mermaid
sequenceDiagram
  participant M as main
  participant A as run_work
  participant C as ConductorWork
  participant R as ComponentRuntime
  participant H as connector import
  participant E as EgressGate
  M->>A: a round
  A->>C: next run
  C-->>A: the work, or none
  A->>R: run the tool with the input
  R->>H: call(method, path, body)
  alt not the run's method and path
    H-->>R: err, nothing sent
  else its call
    H->>E: the request and the body
    E-->>H: the answer, or why nothing was sent
  end
  R-->>A: output or failure, startup_micros
  A->>C: the result
```
