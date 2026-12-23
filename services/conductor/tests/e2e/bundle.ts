// The harness: a fixture written as the one ES module the deploy API takes, in the form the SDK's
// build gives a project but with none of its code. The module imports only the connector's `call`;
// `manifest()` answers the fixture's manifest as the same text at every call; `run(tool, input)`
// hands the tool's function its parsed input and a `call` that takes the request as an object and
// throws a refused call's reason; a tool's failure is thrown as its reason, a string, which
// ComponentizeJS answers as the `result`'s `err`.
import type { ProjectManifest } from "./generated/project.ts";

/** A project the test deploys: its manifest, and the plain JavaScript of one object with a
 * function per tool, each taking the tool's input and `call` and importing nothing. */
export interface Fixture {
  readonly manifest: ProjectManifest;
  readonly tools: string;
}

/** The fixture's bundle, as `uploadVersion` takes it. */
export function bundle(fixture: Fixture): string {
  return `import { call as connector } from "xor:tool/connector@0.2.0";

const MANIFEST = ${JSON.stringify(JSON.stringify(fixture.manifest))};
const tools = (${fixture.tools});

function call(endpoint, request) {
  try {
    return connector(endpoint, JSON.stringify(request));
  } catch (error) {
    const reason = error === null || typeof error !== "object" ? undefined : error.payload;
    throw typeof reason === "string" ? reason : \`the call to \${endpoint} failed\`;
  }
}

export function manifest() {
  return MANIFEST;
}

export function run(tool, input) {
  if (!Object.hasOwn(tools, tool)) throw \`the project has no tool \${tool}\`;
  let parsed;
  try {
    parsed = JSON.parse(input);
  } catch {
    throw "the input is not JSON";
  }
  return JSON.stringify(tools[tool](parsed, call) ?? null);
}
`;
}
