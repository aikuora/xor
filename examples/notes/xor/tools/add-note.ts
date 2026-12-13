// Takes `{"text": ...}` and asks the notes API to create that note; the person who approves the
// call sees that exact text.
import { tool } from "@aikuora/xor";
import { z } from "zod/mini";

import { notes } from "../connectors/notes.ts";

const CREATED = 201;

export const addNote = tool({
  name: "add_note",
  description: "Adds a note with the given text",
  input: z.object({ text: z.string().check(z.minLength(1)) }),
  uses: [notes.create],
  run: async ({ text }, call) => {
    const answer = call(notes.create, { body: { text } });
    if (answer.status !== CREATED) {
      throw `the notes API answered ${answer.status}`;
    }
    return { created: text };
  },
});
