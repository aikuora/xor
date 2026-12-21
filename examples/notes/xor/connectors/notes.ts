// A notes API with one write and one read. The note's text is a fact: the value an approval shows
// and rules read, and the only value a call may send in the body. Listing the notes sends nothing.
import { connector } from "@aikuora/xor";

export const notes = connector({
  name: "notes",
  credential: { kind: "bearer" },
  host: "api.notes.example",
  endpoints: {
    create: { method: "POST", path: "/notes", effect: "write", facts: { text: { in: "body" } } },
    list: { method: "GET", path: "/notes", effect: "read", facts: {} },
  },
});
