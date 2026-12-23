# notes

An agent that keeps a user's notes. It may add a note, a write whose text travels as a declared
fact, the value the approval shows, so the write waits for a person to approve it; and it may list
the notes, a read that runs at once.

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
| `apps/web/src/` | The web app's pages: its entry page and routes, with TanStack Router, and its screens, React components drawn with `@aikuora/ui`'s pieces (the chat's `ChatMessage`, `AgentTurn`, `Working` and `Composer`, and the `ApprovalCard`) from what they are given: signing in, signed out, after a sign-in that failed, or with the provider out of reach; the chat with the assistant, empty, answered, working, or unable to reach it; and each write it asks for, drawn in the chat from the platform's tree of its exact effect by `@aikuora/xor/react`'s `Tree`, opening on the question and the values that leave, with the tool, the method and the address folded under "Details", waiting, being approved or rejected, approved, rejected, expired, failed once approved, or cancelled. Every text in them is drawn as text, never as markup. The pages reach only the app's own server and hold no token |
| `apps/web/server/` | The web app's server, on `node:http`: it serves the built pages under a strict content security policy with Trusted Types, signs the end user in at the provider, keeps their tokens in its own session, talks to the platform for them through `@aikuora/xor/client`, relays their session's events to the page, and reads and answers, as them, the approvals of the writes the agent asks for |

`xor init -T notes` copies `xor/`.

## The web app

An end user signs in at the project's OIDC provider, chats with the agent `assistant` and signs
out. The app's server signs them in with the authorization code flow, PKCE and its own client
secret (oauth4webapi), asking for `openid`, `email`, which the page shows, and `offline_access`,
and keeps their ID and refresh tokens in its memory, behind an HttpOnly cookie that holds only the
session's id. It trades the ID token for a platform token at the project's token exchange, with
the secret console showed the project admin when they added the app, which it reads from its file
at each exchange; it trades again a minute before that token expires, renewing the ID token first
with the refresh token when that one is about to expire too. Every platform call carries that
token, and the browser's `EventSource` reaches the session's events through the app's server,
which reads the platform's stream with it. Signing out revokes every platform token of the person
and ends the session. A sign-in the provider refused, or that came back without its pending
sign-in, ends on a page that says it failed, and one that found the provider out of reach on a
page that says so; both offer to try again.

Each write the agent asks for waits in the chat, where it asked, as a card drawn from the
platform's own tree of its exact effect: the question, the values that leave, the developers'
words, the tool, the method and the address under "Details", and Approve and Reject. The person
answers it through the app's server, which names the approval, the action node and the tree's
version, so only the effect they were shown is approved; after a reload the page reads where each
approval stands from its route, with the tree's version an answer names. The card then says
approved, with the agent's answer after it; rejected, with nothing sent, the agent saying so;
expired with no answer; failed, when the call failed once approved; or cancelled, when its access
was revoked before anyone answered.

A project admin adds the app in `console`, by its client id at the provider, and is shown its
secret once; that secret goes in the file `NOTES_APP_SECRET_FILE` names, on the app's server, and
never in the app's code or its pages. The server's settings:

| Setting | What it is |
|---|---|
| `NOTES_ADDRESS` | The app's address, as a browser reaches it: https, or http only on `localhost` |
| `NOTES_PORT` | The port it listens on, `8080` when not set |
| `NOTES_PLATFORM` | The platform's address |
| `NOTES_PROJECT` | The project's id |
| `NOTES_ISSUER` | The provider's issuer; `NOTES_ISSUER_BASE`, when set, is the origin the server reaches it at, as on a private network |
| `NOTES_PROVIDER` | The provider's name, as the sign-in button says it |
| `NOTES_CLIENT_ID` | The app's client id at the provider, whose redirect address is `<NOTES_ADDRESS>/callback` |
| `NOTES_CLIENT_SECRET_FILE` | The file that holds the app's client secret at the provider |
| `NOTES_APP_SECRET_FILE` | The file that holds the secret the project admin was shown |

Build the pages, then start the server, with Node 22.18 or later, from `apps/web/`:

```sh
pnpm run build
pnpm run start
```

`pnpm run test` runs the server's and the pages' tests.

## How to run it

Deploy the project and govern it as for any project: `xor projects create`, then `xor deploy` in
the folder that holds `xor/`, which prints the changes that wait for a project admin and `+ provider
anthropic, kind anthropic (needs a key)`. In `console`, the project admin approves the version's
changes, enters the notes API's key and enters the key of the provider `anthropic`. The project's id
is the one `xor projects create` printed, also kept in `xor/.xor/project.json`.

## On this repository's local run

`moon run local:up` prints the platform's address, how to sign in, the notes API's key and a model
provider's key to enter through a governance client, since the engine serves no page. Every model call there reaches the test model provider, which
accepts any key and, with nothing scripted, answers from the last message: `add a note <text>` asks
for `add_note` with that text, `list my notes` for `list_notes`, and a tool's result is answered
with its text. After `xor login --operator <platform>`, from this folder, which holds `xor/`:

```sh
xor projects create notes --oidc <issuer> --client-id xor-console
xor deploy
```

Then, through a governance client, approve the version and enter both keys. To talk to Anthropic itself, start the
run with `XOR_EGRESS_MODEL_PROVIDERS= moon run local:up` and enter a real key instead.

`moon run local:up` also prints the app's address and its client id at Dex, `notes-web`. Through a
governance client, add that client id to the project's apps and copy the secret it shows once;
then, from the repository's root, give it to the app, which builds its pages and starts for that
project:

```sh
sh deploy/local/run.sh app-secret <project id>
```

It reads the secret from its input, a line, so paste it and press Enter. Open the app's address
and sign in at Dex as either test user. Run it again with another project's id or a new secret;
the app reads the secret at its next exchange.
