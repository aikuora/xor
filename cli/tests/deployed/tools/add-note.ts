// Takes `{"text": ...}`, asks the notes API to create that note through one call of its run, and
// returns the API's answer as its output. A failure is thrown as a string, the run's error.
import { tool } from "@aikuora/xor";
import { z } from "zod/mini";

import { notes } from "../connectors/notes.ts";

const CREATED = 201;

export const addNote = tool({
  name: "add_note",
  description: "Adds a note",
  input: z.object({ text: z.string().check(z.minLength(1)) }),
  uses: [notes.create],
  run: async ({ text }, call) => {
    const answer = call(notes.create, { body: { text } });
    if (answer.status !== CREATED) {
      throw `the notes API answered ${answer.status}`;
    }
    let note: unknown;
    try {
      note = JSON.parse(answer.body);
    } catch {
      throw "the notes API's answer is not JSON";
    }
    return note;
  },
});
