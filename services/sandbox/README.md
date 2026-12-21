# sandbox

The isolated runner: it starts one process per project with work, and each asks `conductor` for its
project's next run or build. A run's tool runs in
the project's WebAssembly component, in a fresh instance within 30 seconds and 256 MiB, whose only
way out is the calls `conductor` lets its run make, up to 16, each through `egress`. A build compiles a version's bundle into that component with no network and reads
its manifest with nothing granted. It reports how each ended and accepts no connection. It serves
flow 1, the governed write, and the deploy's build.

## How it works

`sandbox`'s main process asks `conductor`'s internal listener (`XOR_SANDBOX_CONDUCTOR_URL`) which
projects have work, every `XOR_SANDBOX_POLL_MILLIS` (100 by default), and starts one process per
project with work and none running: `sandbox project <id>`, the same binary with the same settings,
so no two projects' runs or builds share a process, its memory or its folder. A project process
asks for its project's work, waits the same interval when there is none, exits once it has had none
for 30 seconds, and sends a run's call to `egress` (`XOR_SANDBOX_EGRESS_URL`). A project's
tools are one component, `<project>.wasm` in the folder `XOR_SANDBOX_TOOLS`. Builds compile with
Node (`XOR_SANDBOX_NODE`), the script `XOR_SANDBOX_COMPILER` and the tool interface
`XOR_SANDBOX_WIT`, which the image sets. It refuses to start when any setting is missing or invalid.

```mermaid
flowchart LR
  main["main: one round per poll"]
  supervisor["supervisor: supervise"]
  index["conductor adapter: projects with work"]
  processes["processes adapter: sandbox project id"]
  main --> supervisor
  supervisor -- "which projects have work" --> index
  supervisor -- "one process per project" --> processes
```

```mermaid
flowchart LR
  loop["sandbox project id: asks for work, exits once idle"]
  builds["builds: build_next"]
  source["conductor adapter: builds and their verdicts"]
  compiler["compiler adapter: Node and ComponentizeJS"]
  reader["reader adapter: Wasmtime, nothing granted"]
  loop --> builds
  builds -- "next build, its verdict" --> source
  builds -- "compile the bundle" --> compiler
  builds -- "read the manifest twice" --> reader
  runs["runs: run_work"]
  conductor["conductor adapter: work, calls and results"]
  component["component adapter: Wasmtime, no WASI"]
  host["host adapter: the connector import"]
  egress["egress adapter: the run's calls"]
  loop --> runs
  runs -- "next run, its result" --> conductor
  runs -- "run the tool" --> component
  component -- "a fresh store per run" --> host
  host -- "ask each call" --> conductor
  host -- "only a call conductor issued" --> egress
```

**runs** owns nothing persistent. A project's component is compiled once and cached, and each run
gets a fresh Wasmtime store with no WASI, where the component's `run` export is called with the
run's tool and input: the component imports only `xor:tool/connector`, so it reaches no clock,
randomness, file, network or environment. The connector import refuses any fact in the path or the
query, which nothing sends yet, numbers each call after the ones it let out, and asks `conductor`'s
call route for it: only on `send`, with a request issued for that run, sequence and endpoint
(`<connector>.<endpoint>`), does it send the call's body to `egress`; a refused call fails with its
reason and takes no number. Each run has `RUN_TIME_LIMIT_MILLIS`, 30 seconds of wall time, its connector
calls included, kept by a timeout around the whole run and by an epoch deadline, advanced every 10
milliseconds, that stops code that never yields; and `RUN_MEMORY_MAX_BYTES`, 256 MiB, of every
memory of its component together, kept by the store's limiter, a growth past it trapping. A run
stopped at either fails with that limit as its reason; the limits are injected, so the tests use a
fraction of a second. A tool that cannot be loaded, traps, or
returns more than 65,536 characters fails its run, and its result is reported to `conductor`; if that report fails, the run stays
`running` and the error is dropped, since no unit emits telemetry yet. `startup_micros`
measures from asking for the tool to entering its export, compiling or taking it from the cache and
instantiating it. Interface: `run_work`, `Ports`, `Exits`, `RUN_LIMITS`, and the adapters
`ConductorWork`, `ConductorCalls`, `ComponentRuntime` and `EgressGate`.

**supervisor** owns nothing persistent: each round it asks which projects have work, forgets the
processes that exited, and starts one for each project with work whose process is not running; an
id that is not a UUID starts nothing, since it becomes an argument. The processes die with it.
Interface: `supervise`, `Ports`, and the adapters `ConductorIndex` and `Processes`.

**builds** owns nothing persistent either. Asking for the next build changes nothing in
`conductor`, so a build whose process stopped before reporting is handed out again. The compiler
runs `compiler/compile.mjs` with ComponentizeJS in a process group of its own per build, in an
empty folder that holds only the bundle, with an empty environment, and kills the whole group past
120 seconds, the process ComponentizeJS starts to run the bundle included. The
bundle's top-level code runs while it compiles, inside ComponentizeJS's WebAssembly sandbox, which
has no sockets and sees only the generated sources; the folder and the environment leave it nothing
else to read. The reader calls `manifest` twice, each time in a fresh Wasmtime store and
instance with no WASI and a connector import that stops the component, with 512 MiB of memory and an
epoch deadline of 5 seconds, in an engine of the build's own; nothing the first read leaves reaches
the second, and any other import makes the component fail to load. The version is kept only when both
reads answer the same text, of at most 262,144 bytes; otherwise it is refused with the reason,
which is all that leaves the build. The image's user has a home only for the Wasmtime cache of
ComponentizeJS's own engine, which the compiled code cannot reach. Interface: `build_next`,
`Ports`, and the adapters `ConductorBuilds`, `NodeCompiler` and `ComponentReader`.

## Contracts

Implements the host side of the [tool interface](../../contracts/external/tool.wit), bound with
`wasmtime::component::bindgen!`, so a mismatch fails its build. Consumes the
[work](../../contracts/internal/work.openapi.json) API, its call route included, and `egress`'s `POST /v1/calls` of the
[signed request](../../contracts/internal/signed-request.openapi.json) contract.

## Sensitive zones

Code isolation, whose attack list is `security/code-isolation.md` in the system's direction
repository. A build and a run each have limits on time and memory.

## Use cases

```mermaid
sequenceDiagram
  participant M as main
  participant B as build_next
  participant C as ConductorBuilds
  participant N as NodeCompiler
  participant R as ComponentReader
  M->>B: a round
  B->>C: next build
  C-->>B: the version and its bundle, or none
  B->>N: compile the bundle
  alt it does not compile in time
    N-->>B: why
  else compiled
    N-->>B: the component
    B->>R: read the manifest twice
    R-->>B: two answers, or why it stopped
  end
  B->>C: the manifest, or why the version is refused
```

```mermaid
sequenceDiagram
  participant M as main
  participant A as run_work
  participant C as ConductorWork
  participant R as ComponentRuntime
  participant H as connector import
  participant K as ConductorCalls
  participant E as EgressGate
  M->>A: a round
  A->>C: next run
  C-->>A: the work, or none
  A->>R: run the tool with the input
  loop each call, within the run's time and memory
    R->>H: call(endpoint, request)
    alt facts in the path or the query
      H-->>R: err, nothing sent
    else
      H->>K: the run's next sequence, the endpoint and the body
      alt refused, or a request for another call
        K-->>H: why
        H-->>R: err, nothing sent
      else send
        K-->>H: the request
        H->>E: the request and the body
        E-->>H: the answer, or why nothing was sent
      end
    end
  end
  R-->>A: output, or failure with the limit it reached, startup_micros
  A->>C: the result
```
