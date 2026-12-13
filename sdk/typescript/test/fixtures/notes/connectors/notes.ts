// The notes API, whose host comes from a variable the build replaces.
import { connector } from "@aikuora/xor";

export const notes = connector({
  name: "notes",
  host: process.env.XOR_PUBLIC_NOTES_HOST ?? "api.notes.example",
  credential: { kind: "bearer" },
  endpoints: {
    create: { method: "POST", path: "/notes", effect: "write", facts: { text: { in: "body" } } },
  },
});
