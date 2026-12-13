// The notes API: one write endpoint, whose note's text is a fact in the body. Its host can come
// from XOR_PUBLIC_NOTES_HOST at build, so a deploy can change it without changing the code.
import { connector } from "@aikuora/xor";

export const notes = connector({
  name: "notes",
  host: process.env.XOR_PUBLIC_NOTES_HOST ?? "api.notes.example",
  credential: { kind: "bearer" },
  endpoints: {
    create: { method: "POST", path: "/notes", effect: "write", facts: { text: { in: "body" } } },
  },
});
