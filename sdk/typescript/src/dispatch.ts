// What a project's component exports, given how it sends a call: the manifest, and running one
// of its tools, whose calls may name only the endpoints it lists in `uses`.

import type { Endpoint } from "./connector.ts";
import { manifestOf } from "./project.ts";
import type { Project } from "./project.ts";
import type { Answer, Call } from "./tool.ts";

/** Sends one call: the endpoint's id and the request as JSON. */
export type Send = (endpoint: string, request: string) => Answer;

/** The exports of a project's component. */
export interface Served {
  readonly manifest: () => string;
  readonly run: (tool: string, input: string) => Promise<string>;
}

/** Serves a project; nothing of it is read until an export is called. */
export function serveWith(declared: Project, send: Send): Served {
  return {
    manifest: () => JSON.stringify(manifestOf(declared)),
    run: async (name, input) => {
      const found = declared.tools.find((each) => each.name === name);
      if (found === undefined) {
        throw `the project has no tool ${name}`;
      }
      const uses = new Set(found.uses.map((used) => used.id));
      const call: Call = (endpoint: Endpoint, request) => {
        if (!uses.has(endpoint.id)) {
          throw `${name} does not list ${endpoint.id} in uses`;
        }
        return answer(send, endpoint.id, JSON.stringify(request));
      };
      return found.invoke(input, call);
    },
  };
}

/** Sends the call; the tool interface throws its reason as an error with a string payload. */
function answer(send: Send, endpoint: string, request: string): Answer {
  try {
    return send(endpoint, request);
  } catch (error) {
    const payload: unknown =
      typeof error === "object" && error !== null && "payload" in error ? error.payload : undefined;
    throw typeof payload === "string" ? payload : `the call to ${endpoint} failed`;
  }
}
