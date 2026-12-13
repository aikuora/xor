// The tool interface's side of a project's bundle: `@aikuora/xor/vite`'s entry serves the
// project through it, so a tool reaches outside only through the connector's `call`.

import { call } from "xor:tool/connector@0.2.0";

import { serveWith } from "./dispatch.ts";
import type { Served } from "./dispatch.ts";
import type { Project } from "./project.ts";

export type { Served };

/** Serves a project through the tool interface. */
export function serve(declared: Project): Served {
  return serveWith(declared, call);
}
