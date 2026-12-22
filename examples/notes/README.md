# notes

An agent that keeps a user's notes, and a terminal chat to talk to it. The agent may add a note, a
write whose text travels as a declared fact, the value the approval shows, so the write waits for a
person to approve it; and it may list the notes, a read that runs at once. The chat shows its
answers as the model writes them.

## What it holds

| Path | What it is |
|---|---|
| `xor/connectors/notes.ts` | The notes API: `create` (`POST /notes`, a write whose `text` is a fact in the body) and `list` (`GET /notes`, a read) |
| `xor/tools/add-note.ts` | `add_note`, which takes `{text}` and creates that note |
| `xor/tools/list-notes.ts` | `list_notes`, which takes nothing and answers the text of every note |
| `xor/providers/anthropic.ts` | The model provider `anthropic`, of the kind `anthropic` (the Messages API), whose key a project admin enters in `console` |
| `xor/models/standard.ts` | The model `standard`: Claude Opus 5.5 (`claude-opus-5-5`) on that provider |
| `xor/agents/assistant.ts` | The agent `assistant`, on `standard`, which may use `add_note` and `list_notes` |
| `xor/index.ts` | The project: both tools and the agent |
| `apps/chat/` | The terminal chat, on `@aikuora/xor/client` |

`xor init -T notes` copies `xor/`; copy `apps/chat/` beside it.

## How to run it

Deploy the project and govern it as for any project: `xor projects create`, then `xor deploy` in
the folder that holds `xor/`, which prints the changes that wait for a project admin and `+ provider
anthropic, kind anthropic (needs a key)`. In `console`, the project admin approves the version's
changes, enters the notes API's key and enters the key of the provider `anthropic`. The platform
does not keep a deployed version's component yet: on this repository's local run, place it after
each deploy with `moon run local:tool -- <the project's id> examples/notes/xor`. Then, in
`apps/chat/`, with Node 22.18 or later:

```sh
pnpm install
pnpm start --platform <the platform's address> --project <the project's id>
```

Each option may come from the environment instead: `XOR_PLATFORM` for `--platform`, `XOR_PROJECT`
for `--project`, and `XOR_AGENT` for `--agent`, the agent to talk to, `assistant` when neither names
one. The project's id is the one `xor projects create` printed, also kept in `xor/.xor/project.json`.

The chat opens a session with the agent and reads a line at a time: it sends each line, with an id
it makes so a message sent again after a lost connection starts one turn, and shows the turn as it
happens. The answer's text appears piece by piece; when an attempt of the model is lost after it
wrote some text, the chat erases that text at a terminal, or marks it as lost elsewhere, and shows
the next attempt afresh. Each tool call shows its tool and input, then the approval it waits for, by
id, and its result; a turn that ends for another reason than an answer says why. A write waits until
someone approves it through the platform API:

```sh
curl -X POST <the platform's address>/v1/projects/<the project's id>/approvals/<approval id>/approve
```

Ctrl-D ends the chat.

## On this repository's local run

`moon run local:up` prints the platform's address, how to sign in, the notes API's key and a model
provider's key to enter in `console`, and the line that starts the chat. Every model call there
reaches the test model provider, which accepts any key and, with nothing scripted, answers from the
last message: `add a note <text>` asks for `add_note` with that text, `list my notes` for
`list_notes`, and a tool's result is answered with its text. After `xor login --operator
<platform>`, from this folder, which holds `xor/`:

```sh
xor projects create notes --oidc <issuer> --client-id xor-console
xor deploy
(cd ../.. && moon run local:tool -- <the project's id> examples/notes/xor)
cd apps/chat && pnpm start --platform <platform> --project <the project's id>
```

Then, in `console`, approve the version, enter both keys, and in the chat write `add a note buy
milk`: the tool call waits for its approval, which the `curl` above gives, and its result follows;
`list my notes` lists it at once. To talk to Anthropic itself, start the run with
`XOR_EGRESS_MODEL_PROVIDERS= moon run local:up` and enter a real key instead.
