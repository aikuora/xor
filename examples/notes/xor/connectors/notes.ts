// A notes API with one write. A note's title and text are facts: the values an approval shows and
// rules read, and the only values a call may send in the body.
import { connector } from "@aikuora/xor";

export const notes = connector({
  name: "notes",
  host: "notes.example",
  credential: { kind: "bearer" },
  endpoints: {
    create: {
      method: "POST",
      path: "/notes",
      effect: "write",
      facts: { title: { in: "body" }, text: { in: "body" } },
    },
  },
});
