// The project's entry, its package.json `main`: the tools it deploys. A connector is deployed when
// a listed tool uses it.
import { project } from "@aikuora/xor";

import { whoami } from "./tools/whoami.ts";

export default project({ tools: [whoami] });
