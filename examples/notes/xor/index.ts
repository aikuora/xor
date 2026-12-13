// The project's entry, its package.json `main`: the tools it deploys.
import { project } from "@aikuora/xor";

import { addNote } from "./tools/add-note.ts";

export default project({ tools: [addNote] });
