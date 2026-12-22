// The project of the tests: the notes API, its tool and an agent that offers it, on a model of one
// provider, as the project format's example has them.

import { z } from "zod/mini";

import { agent } from "../src/agent.ts";
import { connector } from "../src/connector.ts";
import { model } from "../src/model.ts";
import { project } from "../src/project.ts";
import { provider } from "../src/provider.ts";
import { tool } from "../src/tool.ts";

export const notes = connector({
  name: "notes",
  host: "api.notes.example",
  credential: { kind: "bearer" },
  endpoints: {
    create: { method: "POST", path: "/notes", effect: "write", facts: { text: { in: "body" } } },
  },
});

export const addNote = tool({
  name: "add_note",
  description: "Adds a note.",
  input: z.object({ text: z.string() }),
  uses: [notes.create],
  run: async ({ text }, call) => call(notes.create, { body: { text } }),
});

export const anthropic = provider({ name: "anthropic", kind: "anthropic" });

export const standard = model({ name: "standard", provider: anthropic, id: "claude-sonnet-4-5" });

export const assistant = agent({
  name: "assistant",
  description: "Keeps the user's notes.",
  instructions: "Add a note when asked to.",
  model: standard,
  tools: [addNote],
});

export const example = project({ tools: [addNote], agents: [assistant] });
