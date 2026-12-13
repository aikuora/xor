// The project of the tests: the notes API and two tools, as the project format's example has them.

import { z } from "zod/mini";

import { connector } from "../src/connector.ts";
import { project } from "../src/project.ts";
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

export const example = project({ tools: [addNote] });
