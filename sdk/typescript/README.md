# sdk-typescript

`@aikuora/xor`, the package a builder writes a project with: its connectors, its tools, its agents
with the models and model providers they run on, and the build that bundles them into the one
module the platform compiles. It serves flow 2, deploying a
project; what each version holds is the project format, `contracts/external/project.schema.json`.
Its `@aikuora/xor/client` is what the builder's app talks to the project's agents with.

```ts
import { agent, connector, model, project, provider, tool } from "@aikuora/xor";
import { z } from "zod/mini";

const notes = connector({
  name: "notes",
  host: "api.notes.example",
  credential: { kind: "bearer" },
  endpoints: {
    create: { method: "POST", path: "/notes", effect: "write", facts: { text: { in: "body" } } },
  },
});

const addNote = tool({
  name: "add_note",
  description: "Adds a note",
  input: z.object({ text: z.string() }),
  uses: [notes.create],
  run: async ({ text }, call) => call(notes.create, { body: { text } }),
});

const anthropic = provider({ name: "anthropic", kind: "anthropic" });
const standard = model({ name: "standard", provider: anthropic, id: "claude-sonnet-4-5" });

const assistant = agent({
  name: "assistant",
  description: "Keeps the user's notes",
  instructions: "Add a note when the user asks for one.",
  model: standard,
  tools: [addNote],
});

export default project({ tools: [addNote], agents: [assistant] });
```

The project's `package.json` names that file as its `main`, and its `vite.config.ts` is
`export { default } from "@aikuora/xor/vite";`. `xor deploy` runs the build. The project brings
`zod` (`^4.6.7`) and Vite (`^8.4.2`) itself, as peer dependencies: the SDK imports only Vite's
types and `zod/mini`'s `toJSONSchema`, and its build uses Vite 8's Rolldown options, so any Vite 8 from 8.4.2 on builds it. Node 22.12 or
later runs it: Vite 8's range without Node 20, past its end of life.

The app opens a session with an agent, sends it a message and reads the answer as the model
writes it:

```ts
import { client } from "@aikuora/xor/client";

const xor = client({ platform: "https://xor.acme.example", project: "<the project's id>" });
const session = await xor.sessions.open("assistant");
const sent = await xor.send(session, "Add a note that says hello.");
for await (const streamed of xor.stream(session)) {
  if (streamed.type === "text") {
    console.log(streamed.piece.session_step, streamed.piece.text);
  } else if (streamed.event.event.type === "turn_ended" && streamed.event.seq > sent.seq) {
    break;
  }
}
```

## How it works

```mermaid
flowchart LR
  code["the project's code: connector, tool, provider, model, agent, project"]
  build["@aikuora/xor/vite: one bundle, .xor/build/project.js"]
  runtime["@aikuora/xor/runtime: manifest and run"]
  wit["xor:tool/connector@0.2.0: call"]
  app["the builder's app"]
  client["@aikuora/xor/client: open, send, stream"]
  sessions["the platform API's session routes"]
  code --> build
  build -- "serves the default export through" --> runtime
  runtime -- "a listed endpoint's call" --> wit
  app --> client
  client -- "fetch and server-sent events" --> sessions
```

**connector** declares a host, the kind of credential the project admin enters, and each endpoint's
method, path, effect and facts; it returns one reference per endpoint, `<connector>.<endpoint>`.
**tool** takes a name, a description, its input as a `zod/mini` schema, the endpoints it `uses`,
and its `run`, whose `call` accepts only those endpoints and only their declared facts, grouped by
where each travels: calling anything else does not type-check, and the runtime refuses it too.
**provider** names a model provider and its kind, `anthropic` (the Messages API) or `openai` (the
Responses API); its address is the kind's own or the operator's, and a project admin enters its key
in `console`. **model** takes a name, its provider as the declared object, its `id` at the provider,
and optionally `reasoning` (`low`, `medium` or `high`) and `output`, the most tokens per call
(8,192 when left out). **agent** takes a name, a description, its instructions, its model and the
tools it offers, each as the declared object, so a reference to anything undeclared, or to a name,
does not type-check. **project** lists the tools and the agents; a connector is deployed when a
listed tool uses it, a model when a listed agent runs on it, and a provider when such a model runs
on it. The manifest writes each tool's input as JSON Schema (Draft 2020-12), with `toJSONSchema`
from `zod/mini`, as the model writes it, so a field with a default may be left out; it refuses two
different declarations of a tool or a connector with one name. Two providers, models or agents with
one name, and an agent offering a tool the project does not list, are written as they are, since a
component's manifest cannot fail with a reason: the platform refuses that version, naming them. The
platform checks every name, count, size and reference again when it keeps the version. Nothing a project declares is read when its module
loads: the manifest is written, and a declaration's fields are read, only when the platform asks,
so the same code always yields the same manifest.

**runtime** is what the bundle's entry exports through the tool interface: `manifest`, the
project's manifest as JSON text, and `run`, which checks the tool's input against its schema, runs
it and returns its output as JSON text. A failure is thrown as a string, the result's error.

**vite** is the build: Vite 8 bundles the `main` file and every dependency into
`.xor/build/project.js`, leaving out only `xor:tool/*`. In the project's own code, outside
`node_modules`, it replaces each read of `process.env.NODE_ENV` and `process.env.XOR_PUBLIC_*` with
its value at build, and fails on any other read of `process.env`, naming the variable and the file,
so nothing else of the builder's machine reaches the platform. Dependencies are not checked: what
they read stays a read, which finds no `process` in the component.

**client** talks to the platform API's session routes with `fetch` and the web's streams only, so
it runs in Node, Deno, a worker or a browser (in a secure context, which `crypto.randomUUID`
needs), and sends no credential: sessions take no identity
yet. `client({ platform, project })` checks the project's id is a UUID. `sessions.open(agent)`
opens a session with an agent of the project's newest version and answers its id. `send(session,
text, id?)` sends a message by an id it makes, a UUID, unless the app passes one, and answers `{id,
seq}`: sending again with that id, as after a connection lost before its answer, gets the same
sequence and never a second turn, while a new message during a turn is refused with `TurnUnderWay`
(409). Any other refusal is a `PlatformError` with its status and the platform's own words, and an
answer outside the contract, or over 1 MiB, an `UnexpectedAnswer`. `stream(session, after?, {
signal }?)` is an async iterator over the session's stream from after the event `after`: each live
piece of text (`type: "text"`, with the session step whose attempt wrote it) and each durable event
(`type: "event"`, `{seq, turn, at, event}`), each checked to be of a kind the platform API names
with every field that kind requires; any other is left out. When the connection drops or the
platform ends it, it connects again after 1 second (`reconnectMs`), doubling up to 30 seconds
while it fails, with `Last-Event-ID` set to the last event it gave, and never gives an event at
or before that one again; a refusal on reconnecting other than 408 or 429, such as a session
gone, ends it. Pieces are not stored, so a reconnection may miss some; the durable `answer` holds
the whole text. When an `attempt_dropped` event names a session step, the app drops the pieces it
showed for that step. Leaving the loop, or aborting `signal`, closes the connection.

The types of the project format and of the tool interface are generated from
`contracts/external/project.schema.json` (json-schema-to-typescript) and `tool.wit` (jco), and the
session client's types and requests from the session routes of
`contracts/external/platform.openapi.json` (orval, `orval.config.ts`), by `pnpm run generate`,
which `pnpm run build` runs before compiling to `dist/`.

## Contracts

It writes the project format, `contracts/external/project.schema.json`, imports the tool
interface, `contracts/external/tool.wit`, and reads the platform API's session routes,
`contracts/external/platform.openapi.json`; they are owned by `conductor` and `sandbox`.

## Tests

`moon run repo:sdk-test` runs Vitest on the manifest (the project format's own example), agents
(models and providers found once through them, tools' inputs as JSON Schema, two declarations with
one name, written for the platform to refuse or refused, an agent offering a tool the project does
not list), dispatch (input checks, endpoints a
tool does not list, a call's failure), the environment check, a real build of the fixture projects
in `test/fixtures`, and the session client against a stand-in platform (opening, a message sent
again with its id, pieces then the whole answer, a reconnection after `Last-Event-ID` with no event
repeated or missed, `TurnUnderWay` on 409, `attempt_dropped`, each kind of durable event whole, one
of an unknown kind or missing a field left out, an answer without its id or sequence, a refused or
aborted stream, and no Node-only API in its code). `moon run repo:typecheck` checks that calls to
an endpoint a tool does not list, and references to a provider, model or tool by name or to the
wrong kind of declaration, fail to type-check.
