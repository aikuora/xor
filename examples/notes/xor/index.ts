// The project's entry, its package.json `main`: the tools and the agent it deploys.
import { project } from "@aikuora/xor";

import { assistant } from "./agents/assistant.ts";
import { addNote } from "./tools/add-note.ts";
import { listNotes } from "./tools/list-notes.ts";

export default project({ tools: [addNote, listNotes], agents: [assistant] });
