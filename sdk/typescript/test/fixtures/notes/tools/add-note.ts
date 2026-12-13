// Adds a note in the mode the build was made for.
import { tool } from "@aikuora/xor";
import { z } from "zod/mini";

import { notes } from "../connectors/notes.ts";

export const addNote = tool({
  name: "add_note",
  description: `Adds a note (${process.env.NODE_ENV})`,
  input: z.object({ text: z.string() }),
  uses: [notes.create],
  run: async ({ text }, call) => call(notes.create, { body: { text } }),
});
