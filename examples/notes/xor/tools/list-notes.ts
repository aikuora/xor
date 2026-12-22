// Takes no input and answers the text of every note the notes API keeps; a read, so it runs
// without waiting for an approval.
import { tool } from "@aikuora/xor";
import { z } from "zod/mini";

import { notes } from "../connectors/notes.ts";

const LISTED = 200;
const note = z.object({ text: z.string() });

export const listNotes = tool({
  name: "list_notes",
  description: "Lists the text of every note",
  input: z.object({}),
  uses: [notes.list],
  run: async (_, call) => {
    const answer = call(notes.list, {});
    if (answer.status !== LISTED) {
      throw `the notes API answered ${answer.status}`;
    }
    const kept = z.array(note).parse(JSON.parse(answer.body));
    return { notes: kept.map(({ text }) => text) };
  },
});
