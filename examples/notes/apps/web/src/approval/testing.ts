// The tree the tests draw, read and answer: the approval of the notes tool's write, as the platform
// shows it, with the words, value, connector and version each test gives.
import type { InterfaceTree } from "@aikuora/xor/client";

export interface Shown {
  readonly words?: string;
  readonly value?: string;
  readonly connector?: string;
  readonly version?: number;
}

const ACTIONS = ["approve", "reject"] as const;

/** The approval of `add_note({text: value})`, as the platform shows it, its fields as it lists them. */
export function addNote({
  words = "Adds a note with the given text",
  value = "hello",
  connector = "notes",
  version = 1,
}: Shown = {}): InterfaceTree {
  const answers = ACTIONS.map((action) => ({ kind: "action" as const, id: action, action }));
  const fact = { kind: "fact" as const, id: "fact-text", name: "text", in: "body" as const, value };
  const said = { kind: "text" as const, id: "description", text: words };
  return {
    id: "3f6c1a9e-2b7d-4e15-8a40-6d9b2c7e1f03",
    version,
    root: {
      children: [said, fact, ...answers],
      connector,
      host: "api.notes.example",
      id: "effect",
      kind: "effect",
      method: "POST",
      path: "/notes",
      tool: "add_note",
      write: true,
    },
  };
}
