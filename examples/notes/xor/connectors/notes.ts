// A notes API with one write. The note's text is a fact: the value an approval shows and rules
// read, and the only value a call may send in the body.
import { connector } from "@aikuora/xor";

export const notes = connector({
  name: "notes",
  credential: { kind: "bearer" },
  host: "api.notes.example",
  endpoints: {
    create: { method: "POST", path: "/notes", effect: "write", facts: { text: { in: "body" } } },
  },
});
