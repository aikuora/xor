// The notes project: the connector `notes`, with a bearer credential, a write that creates a note
// and a read that lists them; the tools `add_note` and `list_notes`; and the agent `assistant` on a
// model of the provider `anthropic`. These are the names the test model provider answers by
// default.
import type { Fixture } from "../bundle.ts";

/** The notes API's answers to a created note and to the list. */
const CREATED = 201;
const LISTED = 200;

export const notes: Fixture = {
  manifest: {
    format: 1,
    connectors: [
      {
        name: "notes",
        host: "api.notes.example",
        credential: { kind: "bearer" },
        endpoints: {
          create: {
            method: "POST",
            path: "/notes",
            effect: "write",
            facts: { text: { in: "body" } },
          },
          list: { method: "GET", path: "/notes", effect: "read", facts: {} },
        },
      },
    ],
    tools: [
      {
        name: "add_note",
        description: "Adds a note with the given text",
        input: {
          type: "object",
          properties: { text: { type: "string", minLength: 1 } },
          required: ["text"],
          additionalProperties: false,
        },
        uses: ["notes.create"],
      },
      {
        name: "list_notes",
        description: "Lists the text of every note",
        input: { type: "object", properties: {}, additionalProperties: false },
        uses: ["notes.list"],
      },
    ],
    providers: [{ name: "anthropic", kind: "anthropic" }],
    models: [{ name: "standard", provider: "anthropic", id: "claude-opus-5-5" }],
    agents: [
      {
        name: "assistant",
        description: "Adds and lists the user's notes",
        instructions:
          "You keep the user's notes: add one with add_note, list them with list_notes.",
        model: "standard",
        tools: ["add_note", "list_notes"],
      },
    ],
  },
  tools: `{
    add_note(input, call) {
      const answer = call("notes.create", { body: { text: input.text } });
      if (answer.status !== ${CREATED}) throw \`the notes API answered \${answer.status}\`;
      return { created: input.text };
    },
    list_notes(input, call) {
      const answer = call("notes.list", {});
      if (answer.status !== ${LISTED}) throw \`the notes API answered \${answer.status}\`;
      return { notes: JSON.parse(answer.body).map((note) => note.text) };
    },
  }`,
};
