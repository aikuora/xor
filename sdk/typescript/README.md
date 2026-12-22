# sdk-typescript

`@aikuora/xor`, the package a builder writes a project with: its connectors, its tools, its agents
with the models and model providers they run on, and the build that bundles them into the one
module the platform compiles. It serves flow 2, deploying a
project; what each version holds is the project format, `contracts/external/project.schema.json`.
Its `@aikuora/xor/client` is what the builder's app talks to the project's agents with, as the end
user it signed in, and `@aikuora/xor/react` draws, with the app's own components, what the platform
shows a person to answer.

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

The app's server trades the ID token the project's provider made for the app, when it signed the
end user in, for a platform token, with the app's client id and the secret the project admin was
shown when they added the app; then it opens a session with an agent as that person, sends it a
message and reads the answer as the model writes it:

```ts
import { client, exchange } from "@aikuora/xor/client";

const where = { platform: "https://xor.acme.example", project: "<the project's id>" };
const app = { clientId: "<the app's client id>", secret: "<the app's secret>" };
const traded = await exchange({ ...where, idToken: "<the end user's ID token>", app });
const xor = client({ ...where, token: () => traded.token });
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
  client["@aikuora/xor/client: exchange, revoke, open, send, stream"]
  sessions["the platform API's token and session routes"]
  code --> build
  build -- "serves the default export through" --> runtime
  runtime -- "a listed endpoint's call" --> wit
  app --> client
  client -- "fetch and server-sent events, with a platform token" --> sessions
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

**client** talks to the platform API's token, tool-call, approval and session routes with `fetch`
and the web's streams only, so it runs in Node, Deno, a worker or a browser (in a secure context,
which `crypto.randomUUID` needs); the token routes need the app's secret, which only a server keeps.
`exchange({ platform, project, idToken, app })` trades the ID token the project's provider made for
the app, with `app`'s `clientId` and `secret` in HTTP Basic, form-encoded as RFC 8693 and RFC 6749
put it, and answers `{token, expiresAt}`: a platform token of the person the ID token names, which
lasts as long as the platform's operator set and never past the ID token, so the app trades again
before `expiresAt`. A refusal is a `TokenRefused` with its `error`: `invalid_client` (401) for an id
and secret that are not an app the project lists, `temporarily_unavailable` (502) when the platform
could not reach the provider's keys, otherwise (400) `invalid_request`, `unsupported_grant_type` or
`invalid_grant`, which never says why an ID token was refused. `revoke({ platform, project, token,
app })` signs out the person a platform token of theirs names, expired or not, as RFC 7009 puts it:
every platform token and ID token of theirs issued until then stops. `client({ platform, project,
token })` checks the project's id is a UUID; `token` answers the end user's current platform token,
and the client asks it before each call, each time the stream connects again included, sends it as
`Authorization: Bearer`, and neither keeps nor logs it; when it fails, the call fails with its
error, and a stream connecting again ends with it rather than asking again. `toolCalls.request(tool, input)` asks for a
call of one of the project's tools with its input, a JSON object, queued at once, and answers `{id,
state: "queued"}`; each call its run makes that writes waits for the approval of the person the
token names. `toolCalls.read(id)` answers where the call stands, `{id, tool, state, output,
approval_id}`: `waiting` on the approval `approval_id`, `queued`, `running`, `succeeded` with its
output, `failed`, `diverged`, or `rejected` or `expired`, with nothing sent. `approvals.read(id)`
answers an approval of that person's, `{id, state, tree}`: `pending`, `approved`, `rejected`,
`expired` or `cancelled`, and the interface tree it is shown in, rebuilt from the fields the
platform API names, which `<Tree>` draws as it is. `approvals.answer(id, node, version)` answers it
with the id of an action node of that tree and the tree's version, as `<Tree>`'s `onAct` gives them,
and answers the approval as it then stands; an approval already answered, expired or cancelled,
another version, or a node that is no action of the tree is refused with `AnswerRefused` (409),
after which reading the approval again says where it stands. An id that is not a UUID is refused
before anything is sent. For an app whose server relays them to its pages, `eventFrom(value)` and
`approvalFrom(value)` read a durable event and an approval as the stream and `approvals.read` do,
answering `undefined` for anything else. `sessions.open(agent)` opens a session with an agent of the
project's newest version and answers its id. `send(session, text, id?)` sends a message by an id it
makes, a UUID, unless the app passes one, and answers `{id, seq}`: sending again with that id, as
after a connection lost before its answer, gets the same sequence and never a second turn, while a
new message during a turn is refused with `TurnUnderWay` (409). Any other refusal is a
`PlatformError` with its status and the platform's own words, and an answer outside the contract, or
over 1 MiB, an `UnexpectedAnswer`, on every route. `stream(session, after?, { signal }?)` is an
async iterator over the session's stream from after the event `after`: each live piece of text
(`type: "text"`, with the session step whose attempt wrote it) and each durable event (`type:
"event"`, `{seq, turn, at, event}`), each checked to be of a kind the platform API names with every
field that kind requires, a `tool_waiting` with the interface tree its approval is shown in, each
node of it of a kind the platform API names with its fields; any other is left out. When the
connection drops or the platform ends it, it connects again after 1 second (`reconnectMs`), doubling
up to 30 seconds while it fails, with `Last-Event-ID` set to the last event it gave, and never gives
an event at or before that one again; a refusal on reconnecting other than 408 or 429, such as a
session gone or a token refused, ends it. Pieces are not stored, so a reconnection may miss some;
the durable `answer` holds the whole text. When an `attempt_dropped` event names a session step, the
app drops the pieces it showed for that step. Leaving the loop, or aborting `signal`, closes the
connection.

**react** offers `<Tree tree components onAct>`, which draws an interface tree, `{id, version,
root}`, such as the exact effect of a write that waits for its person. Each node has an id, may have
children, and is of one kind: `effect` (the tool, its connector and host, the method, the path, and
whether it writes), `fact` (its name, where it travels, `in`, and its value, any JSON value), `text`
(a text the project's developers wrote) or `action` (`approve` or `reject`). `Tree` draws each node
with the component `components` gives for its kind, passing it the node and its children already
drawn, a fact's component also its value as the JSON text it leaves as (`"hello"`, never `hello`),
and an action's component `act`, which calls `onAct(node, version)` with the tree's version. It adds
no element or style of its own and never sets markup: every value reaches the app's components as
data, which React draws as text. A tree holding a node of a kind it does not know is not drawn at
all, so no answer is offered for an effect shown in part. React 19.3 is an optional peer dependency,
needed only by this entry, so a project that only writes tools installs no React.

The types of the project format and of the tool interface are generated from
`contracts/external/project.schema.json` (json-schema-to-typescript) and `tool.wit` (jco), and the
client's types and requests from the token, tool-call, approval and session routes of
`contracts/external/platform.openapi.json` (orval, `orval.config.ts`), by `pnpm run generate`,
which `pnpm run build` runs before compiling to `dist/`.

## Contracts

It writes the project format, `contracts/external/project.schema.json`, imports the tool
interface, `contracts/external/tool.wit`, and reads the platform API's token, tool-call, approval
and session routes,
`contracts/external/platform.openapi.json`; they are owned by `conductor` and `sandbox`.

## Tests

`moon run repo:sdk-test` runs Vitest on the manifest (the project format's own example), agents
(models and providers found once through them, tools' inputs as JSON Schema, two declarations with
one name, written for the platform to refuse or refused, an agent offering a tool the project does
not list), dispatch (input checks, endpoints a tool does not list, a call's failure), the
environment check, a real build of the fixture projects in `test/fixtures`, and the session client
against a stand-in platform (opening, a message sent again with its id, pieces then the whole
answer, a reconnection after `Last-Event-ID` with no event repeated or missed, `TurnUnderWay` on
409, `attempt_dropped`, each kind of durable event whole, one of an unknown kind or missing a field
left out, a `tool_waiting` whose tree lacks a field or holds a node of an unknown kind left out, an
answer without its id or sequence, a refused or aborted stream, and no Node-only API in its code),
the platform token against the same stand-in (the exchange's and the revocation's forms and HTTP
Basic, each refusal's code, an exchange's answer without a bearer token or a lifetime, the token
asked for before each call and again when the stream connects again, a token that cannot be had,
for a call or as the stream connects again, and
nothing written to the console), the tool-call and approval routes against the same stand-in (what
each sends and carries, each answer rebuilt with only the contract's fields, one outside the
contract refused, `AnswerRefused` on 409 and never `TurnUnderWay`, an id that is not a UUID refused
before sending, an approval's tree drawn by `<Tree>` as it was read, and the readers for an app's
pages), and the React adapter (each node drawn with the app's component for its kind and nothing of
its own, markup in a text or a value drawn as text, an action answering with its node and the tree's
version, a tree with a node of an unknown kind left undrawn, and React imported by that entry
alone). `moon run repo:typecheck` checks that calls to an endpoint a tool does not list, and
references to a provider, model or tool by name or to the wrong kind of declaration, fail to
type-check.