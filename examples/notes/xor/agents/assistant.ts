// An assistant that keeps the user's notes: it may add a note, which waits for a project admin's
// approval, and list the notes, which runs at once.
import { agent } from "@aikuora/xor";

import { standard } from "../models/standard.ts";
import { addNote } from "../tools/add-note.ts";
import { listNotes } from "../tools/list-notes.ts";

const INSTRUCTIONS = `You keep the user's notes.
When the user asks you to note, remember or write down something, add it as one note with add_note, in the user's own words.
When the user asks what their notes say, list them with list_notes and answer from what it returns; never invent a note.
Adding a note waits for a person to approve it: say so when you add one, and say plainly when a tool fails.
Answer briefly.`;

export const assistant = agent({
  name: "assistant",
  description: "Adds and lists the user's notes",
  instructions: INSTRUCTIONS,
  model: standard,
  tools: [addNote, listNotes],
});
