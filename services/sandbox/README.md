# sandbox

The isolated runner: it starts one process per project with work, and each asks `conductor` for its
project's runs, as many at once as its bounds admit, and its next build. Each run's tool runs in
the WebAssembly component its version's build kept, in a fresh instance of its own within 30
seconds and 256 MiB, beside the project's other runs, and its only way out is the calls
`conductor` lets it make, up to 16, each through `egress`. Each component is compiled once and kept,
so a process started after idling loads it instead of compiling. A build compiles a version's
bundle into a component with no network, reads its manifest with nothing granted, and sends the
component to `conductor`, which keeps it with the version. It reports how each ended and accepts no
connection. It serves flow 1, the governed write, and the deploy's build.

## How it works

`sandbox`'s main process asks `conductor`'s internal listener (`XOR_SANDBOX_CONDUCTOR_URL`) which
projects have work, with `sandbox`'s key to `conductor`, which it alone reads, from the file
`XOR_SANDBOX_CONDUCTOR_KEY_FILE`, every `XOR_SANDBOX_POLL_MILLIS` (100 by default), and starts one process per
project with work and none running: `sandbox project <id>`, the same binary, so no two projects'
runs or builds share a process, its memory or its folder. The main process runs as root in its
container, with every capability dropped but `SETUID`, `SETGID`, `CHOWN`, `FOWNER` and
`DAC_OVERRIDE`, and with `no-new-privileges`, and starts each project process under a user of its
own, through `std`'s `CommandExt::uid` and `gid`, which also drop the supplementary groups: its uid
and gid come from a counter that starts at 100000 at each start and never gives one twice, so the
process holds no capability, and the kernel refuses it the memory, environment and tracing of every
other process (`/proc/<pid>/mem` and `environ` included). At each start of a project process, the
main process gives the project's kept folder, `<project>/` in `XOR_SANDBOX_COMPILED`, to that
process's user with mode 0700, only the folder and never what an earlier process left in it, nor a
folder that is a link; it makes the process a home of its own user in `XOR_SANDBOX_HOMES`, mode
0700, as its `HOME`, `TMPDIR` and working folder, where a build's Node keeps its cache, and removes
it once the process exited. It passes a project process only the settings it reads, its home and
its folders: `XOR_SANDBOX_CONDUCTOR_URL`, `XOR_SANDBOX_EGRESS_URL`, `XOR_SANDBOX_CA_FILE`, `XOR_SANDBOX_COMPILED`,
`XOR_SANDBOX_POLL_MILLIS`, `XOR_SANDBOX_NODE`, `XOR_SANDBOX_COMPILER`, `XOR_SANDBOX_WIT`,
`XOR_SANDBOX_PROJECT_RUNS` and `XOR_SANDBOX_PROJECT_MEMORY_MIB` when set. `sandbox`'s key to
`conductor` is mounted in a folder only root reaches (`/var/lib/xor/keys/` in the image), and
`XOR_SANDBOX_HOMES` too is read only by the main process. At start, before any project process, it
empties `XOR_SANDBOX_COMPILED`, every project's folder and file, and `XOR_SANDBOX_HOMES`, and
refuses to start if it cannot; then it draws a key of 32 bytes from `/dev/urandom`. Each project process gets
only its project's keys, written to its standard input, which then closes, never through an
argument, the environment or a file: the key that tags its kept components, the HMAC-SHA256 of the
project's id under the drawn key, then its project's own key to `conductor`, the HMAC-SHA256 of the
project's id, as text, under `sandbox`'s key to `conductor`. A project process reads exactly those
64 bytes before anything else and refuses to start without them, and sends its project's own key,
in unpadded base64url, as the bearer credential of every call of the work API, which `conductor`
takes on no other project's routes.

A project process asks `conductor` for its project's runs while it can admit one more, and for its
next build when none is under way. It runs each run as a task of its own and reports its result as
soon as it ends; each round waits the same interval at most, or less if a run ends and frees room
or the build ends. It counts as busy while any run is in flight, exits once it has taken no run,
built nothing, and had no run in flight and no build under way for 30 seconds, and sends a run's call to `egress` (`XOR_SANDBOX_EGRESS_URL`). `conductor` and `egress`
are `https` URLs (`http` only on the loopback, where the tests' fakes listen), reached over TLS 1.3
trusting only the installation's authority, in the file `XOR_SANDBOX_CA_FILE`; each process builds
one client of each at start, shared by its runs and its build. Two settings bound its runs,
with no other cap in the code:

| Setting | Default | What it bounds |
|---|---|---|
| `XOR_SANDBOX_PROJECT_RUNS` | 64 | The runs a project process holds at once |
| `XOR_SANDBOX_PROJECT_MEMORY_MIB` | 16384, 64 runs' 256 MiB | The memory those runs' limits reserve together, in MiB |

A run is taken only when a slot is free and its whole memory limit, 256 MiB, fits in what is left of
the budget; it reserves that up front and frees it when it ends, so a run admitted is never refused
memory because of the runs beside it. A run past either bound is not asked for: it stays queued in
`conductor` until a run ends, and never fails for that. Builds run one at a time beside the runs:
asking for runs never waits on a build, and a build that compiles for up to 120 seconds holds up
no run of its project.

A run's tools are the component its version's build kept, which `conductor` answers by the
version, and a project's compiled components are kept in `<project>/` of the folder
`XOR_SANDBOX_COMPILED`, which the image sets to `/var/lib/xor/compiled`. A project with no version
has no component, so its runs fail. Builds compile with Node (`XOR_SANDBOX_NODE`), the script `XOR_SANDBOX_COMPILER` and the tool
interface `XOR_SANDBOX_WIT`, which the image sets. It refuses to start when any setting it needs is
missing or invalid: a bound that is not a whole number, no run, a budget below one run's 256 MiB,
or a compiled folder that does not exist.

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
  loop["sandbox project id: runs and one build at once, exits once both idle"]
  builds["builds: build_next"]
  source["conductor adapter: builds, their components and verdicts"]
  compiler["compiler adapter: Node and ComponentizeJS"]
  reader["reader adapter: Wasmtime, nothing granted"]
  loop --> builds
  builds -- "next build, its verdict" --> source
  builds -- "compile the bundle" --> compiler
  builds -- "read the manifest twice" --> reader
  runs["runs: Running, each run a task"]
  conductor["conductor adapter: work, components, calls and results"]
  component["component adapter: Wasmtime, no WASI, kept components"]
  host["host adapter: the connector import"]
  egress["egress adapter: the run's calls"]
  loop --> runs
  runs -- "next run, its result" --> conductor
  runs -- "run the tool" --> component
  component -- "a fresh store and instance per run" --> host
  host -- "ask each call" --> conductor
  host -- "only a call conductor issued" --> egress
```

**runs** owns nothing persistent but its project's kept compiled component. Each run's work names
its version and the SHA-256 of the component that version's build kept; a run whose work names
neither, or only one, or either in another form than a UUID and 64 lowercase hexadecimal digits,
fails, reading nothing. Each component is loaded once per
process, on a blocking thread so the runs waiting for it hold none of the async ones, and cached by
its SHA-256, so runs of two versions run side by side, each from its own; each run gets a fresh
Wasmtime store and instance of its own with no WASI, running at once beside the others, where the
component's `run` export is called
with the run's tool and input: the component imports only `xor:tool/connector`, so it reaches no
clock, randomness, file, network, environment or other run. The connector import refuses any fact in the path or the
query, which nothing sends yet, numbers each call after the ones it let out or got back, and asks
`conductor`'s call route for it: only on `send`, with a request `conductor` signed for that run,
sequence and endpoint (`<connector>.<endpoint>`), naming its step, does it send the request as it
came and the call's body to `egress`; it reads the request's claims only to take it for that call,
and holds no key to check its signature, which `egress` and the record check; on
`replay` it returns the answer the step saved in an earlier attempt, and nothing leaves; a refused
call fails with its reason and takes no number. A call answered `wait`, or refused `diverged` or
`uncertain`, traps, so the tool's code goes no further, and the attempt ends there: `waiting`, its
run run again from its start once its call is approved, `diverged`, or `failed` as uncertain. Each
run has `RUN_TIME_LIMIT_MILLIS`, 30 seconds of wall time, its connector
calls included, kept by a timeout around the whole run and by an epoch deadline, advanced every 10
milliseconds, that stops code that never yields; and `RUN_MEMORY_MAX_BYTES`, 256 MiB, of every
memory of its component together, kept by the store's limiter, a growth past it trapping. A run
that computes yields to the others at each tick, so one stopped at a limit, or trapping, never
stops or slows the runs beside it. A run stopped at either limit fails with that limit as its
reason; the limits are injected, so the tests use a fraction of a second. A tool that cannot be
loaded, traps, or returns more than 65,536 characters fails its run, the last with the output
`the tool's output is too large`, and the attempt's result, `succeeded`, `failed`, `waiting` or
`diverged`, is reported to `conductor`; if that report fails, the run stays `running` and the error is dropped, since no unit
emits telemetry yet. `startup_micros` measures from asking for the tool to entering its export:
loading the component the first time, from its kept file or by compiling it, or taking it from the
cache after, and instantiating it; `run_micros`, the attempt's whole time in `sandbox`, from taking
the run to its end, its start included.

A kept compiled component is the file `<name>` in its project's folder, its first 32 bytes a tag
and the rest the bytes Wasmtime's `Component::serialize` gave. `<name>` is the SHA-256 of the
component, a dash, and the SHA-256 of Wasmtime's compatibility hash of the engine, fed
byte by byte to SHA-256 so it is the same in every process; both in lowercase hex. The tag is the
HMAC-SHA256, under the project's key, of the name and the compiled bytes, so it binds them to this
project, this component, this engine and this start of `sandbox`; since the folder is emptied at
each start, a tag that fails is never a leftover, only a file put there. A process loading a run's
component works out the name from the SHA-256 the run's work names, without reading the component,
and checks the kept file's tag in constant time; only then does it deserialize the file, in the one
function of Xor allowed `unsafe` code, since Wasmtime runs deserialized bytes as native code without
checking them. A file that is missing, over 512 MiB, fails its tag (changed, another project's, kept
for another of its components, or kept under the key of an earlier start) or does not deserialize is
removed, and the component is read from `conductor` by the run's version, at most 64 MiB, and
compiled and kept only once its bytes have the SHA-256 the work names; otherwise the run fails with
nothing compiled or kept, and the next run reads it again. A component is kept written whole as
`<name>.partial` beside it and renamed into place, after which every other file of the project's
folder goes, so the folder keeps only the file kept last. A component that cannot be kept still
runs, and the next process compiles it again. After `sandbox` restarts, every project's first run compiles. Interface: `Running`,
`Ports`, `Exits`, `Parallelism`, `NoRunFits`, `RUN_LIMITS`, and the adapters `ConductorWork`,
`ConductorCalls`, `ConductorComponents`, `ComponentRuntime`, `Kept` and `EgressGate`.

**supervisor** owns nothing persistent: each round it asks which projects have work, forgets the
processes that exited, and starts one for each project with work whose process is not running,
writing its project's keys to it; an id that is not a UUID starts nothing, since it becomes an
argument, each under the next user of `users`, with its folders as `Lodging` names them. The
processes end with the container, which ends when the main process does. Interface: `supervise`,
`Ports`, `users`, and the adapters `ConductorIndex`, `Processes` and `Lodging`.

**builds** owns nothing persistent either. Asking for the next build changes nothing in
`conductor`, so a build whose process stopped before reporting is handed out again. The compiler
runs `compiler/compile.mjs` with ComponentizeJS in a process group of its own per build, in an
empty folder of its process's home that holds only the bundle, with an environment of only that
home, as `HOME` and `TMPDIR`, and kills the whole group past 120 seconds, the process ComponentizeJS
starts to run the bundle included. The bundle's top-level code runs while it compiles, inside
ComponentizeJS's WebAssembly sandbox, wizer, which has no sockets and sees only the generated
sources, and of the environment only `HOME`, which wizer's Wasmtime needs to find its cache in the
home, since the process's user has no entry in the image's users; the folder and the environment
leave it nothing else to read. Each process's home, and so that cache, is its own, so no project's
build reads native code another project's build left. The reader calls `manifest` twice, each time in a fresh Wasmtime store and
instance with no WASI and a connector import that stops the component, with 512 MiB of memory and an
epoch deadline of 5 seconds, in an engine of the build's own; nothing the first read leaves reaches
the second, and any other import makes the component fail to load. The version is kept only when both
reads answer the same text, of at most 262,144 bytes, and the component is at most 64 MiB;
otherwise it is refused with the reason, which is all that leaves the build. A kept version's
component goes to `conductor` first, as `application/wasm`, then the result, which names the
component's SHA-256; when `conductor` refuses either or cannot be reached, the version still
builds and is handed out again. The image's user has a home only for the Wasmtime cache of
ComponentizeJS's own engine, which the compiled code cannot reach. Interface: `build_next`,
`Ports`, and the adapters `ConductorBuilds`, `NodeCompiler` and `ComponentReader`.

## Contracts

Implements the host side of the [tool interface](../../contracts/external/tool.wit), bound with
`wasmtime::component::bindgen!`, so a mismatch fails its build. Consumes the
[work](../../contracts/internal/work.openapi.json) API, its call route and its components included,
the list of projects with work with `sandbox`'s key and each project's routes with its own key,
and `egress`'s `POST /v1/calls` of the
[signed request](../../contracts/internal/signed-request.openapi.json) contract.

## Data

`runs` keeps each project's compiled component as a file of the project's own folder, every folder
in `XOR_SANDBOX_COMPILED`. [How it works](#how-it-works) says how `sandbox` empties
`XOR_SANDBOX_COMPILED` at start and how a kept file is named, tagged, checked and replaced.

```mermaid
erDiagram
  COMPILED_FOLDER ||--o{ PROJECT_FOLDER : "holds, one per project"
  PROJECT_FOLDER ||--o{ KEPT_COMPONENT : "keeps"
```

- **compiled folder:** `XOR_SANDBOX_COMPILED`, one per `sandbox`; nothing in it outlives a start
  of `sandbox`, since the start empties it.
- **project folder:** `<project>/`, named by the project's id, made when the project's process
  first keeps its component.
- **kept component:** `<name>`, its 32-byte tag, then the bytes Wasmtime serialized; after each
  keep the only file of its folder, the one for the component and engine kept last.

## Sensitive zones

Code isolation, whose attack list is `security/code-isolation.md` in the system's direction
repository. A build and a run each have limits on time and memory. A kept compiled component runs
as native code once deserialized, so only a file whose tag the project's key checks is ever
deserialized. The attack that replaces or alters a project's kept compiled component, so a run
loads native code `sandbox` did not compile, has its tests in
`src/runs/adapters/component/tests/kept.rs`: an altered body or tag
(`a_kept_file_with_one_byte_changed_in_its_body_or_its_tag_is_removed_and_compiled_again`),
another project's file (`another_projects_kept_file_under_this_projects_name_is_not_loaded`), one
kept for the project's earlier component
(`a_file_kept_for_the_projects_earlier_component_is_not_loaded_under_its_new_ones_name`, and
`a_changed_project_component_gets_a_new_name_and_its_own_compile`), one kept before `sandbox`
restarted (`a_file_kept_before_a_restart_under_another_main_key_is_not_loaded`), and the emptying
itself (`everything_kept_before_a_start_is_gone_once_the_folder_is_emptied` and
`a_start_whose_folder_cannot_be_emptied_fails`), not that the start calls it; the key's path has
`the_keys_reach_a_project_process_only_on_its_standard_input` in
`src/supervisor/adapters/processes/tests.rs`. A project process reading another's memory,
environment, kept folder or `sandbox`'s key is refused by its user of its own: the counter
(`each_process_gets_a_user_no_other_process_ever_had`, in `src/supervisor/domain/mod.rs`), each process's user, group, kept folder and
home, its own with mode 0700, which tests running as root check under users from 100000
(`a_process_runs_as_its_own_user_with_its_kept_folder_and_home_its_own`), a kept folder that is a
link (`a_kept_folder_that_is_a_link_starts_no_process`), a home removed once its process exited
(`a_process_that_exited_is_forgotten_with_its_home`), and only the settings a project process
reads (`the_keys_reach_a_project_process_only_on_its_standard_input`). A run that would load a component its version's build did
not keep has its tests in `src/runs/adapters/component/tests/versions.rs`: bytes whose SHA-256 is
not the one the run's version keeps
(`a_component_whose_sha256_is_not_the_one_its_version_keeps_is_neither_run_nor_kept`), and runs of
two versions in one process
(`runs_of_two_versions_run_side_by_side_each_from_the_component_its_own_build_kept`). A tag that
fails is not recorded yet.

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
  alt kept
    B->>C: the component, as application/wasm
    B->>C: the manifest and the component's SHA-256
  else refused
    B->>C: why the version is refused
  end
```

```mermaid
sequenceDiagram
  participant M as main
  participant A as Running
  participant C as ConductorWork
  participant R as ComponentRuntime
  participant H as connector import
  participant K as ConductorCalls
  participant E as EgressGate
  M->>A: take
  loop while a slot is free and a run's memory fits in the budget
    A->>C: next run
    C-->>A: the work, or none
  end
  A->>R: each run taken, as a task of its own: run the tool with the input
  loop each call, within the run's time and memory
    R->>H: call(endpoint, request)
    alt facts in the path or the query
      H-->>R: err, nothing sent
    else
      H->>K: the run's next sequence, the endpoint and the body
      alt refused, or a request for another call
        K-->>H: why
        H-->>R: err, nothing sent
      else replay
        K-->>H: the step's saved answer
        H-->>R: the answer, nothing sent
      else wait, diverged or uncertain
        K-->>H: the decision
        H-->>R: trap, the attempt ends there
      else send
        K-->>H: the request
        H->>E: the request and the body
        E-->>H: the answer, or why nothing was sent
      end
    end
  end
  R-->>A: output, failure with the limit it reached, or the call it stopped at, startup_micros
  A->>C: the result, waiting or diverged included, and run_micros, as soon as the attempt ends
  M->>A: wait for a run to end, or the poll interval
```

```mermaid
sequenceDiagram
  participant R as ComponentRuntime
  participant K as Kept
  participant F as the project's folder
  participant W as Wasmtime
  participant C as ConductorComponents
  R->>K: the component of the run's SHA-256, on the first run that names it
  K->>K: its name, from that SHA-256 and the engine
  K->>F: read the file of that name
  alt its tag checks
    K->>W: deserialize it
    W-->>K: the component, or why not
  end
  alt missing, its tag fails, or it does not deserialize
    K->>F: remove it
    R->>C: the component of the run's version
    C-->>R: its bytes, at most 64 MiB
    alt their SHA-256 is not the run's
      R-->>R: the run fails, nothing compiled or kept
    else
      R->>K: compile and keep them
      K->>W: compile the component
      K->>F: write it tagged beside, rename it into place, remove the others
    end
  end
  K-->>R: the component, cached by its SHA-256
```
