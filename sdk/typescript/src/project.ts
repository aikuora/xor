// A project: the tools it deploys. Connectors are found through each tool's `uses`, so what no
// listed tool uses is not deployed.

import type { ConnectorDeclaration, Endpoint } from "./connector.ts";
import type { Connector as ConnectorManifest, ProjectManifest } from "./generated/project.ts";
import type { Tool } from "./tool.ts";

/** The project format this SDK writes: the major of `project.schema.json`'s `x-version`. */
export const FORMAT = 1;

/** A project as the builder writes it, the default export of its entry file. */
export interface Project {
  readonly tools: readonly Tool[];
}

/** Declares a project. Its tools are read when the platform asks for the manifest or a run. */
export function project(declaration: Project): Project {
  return Object.freeze({
    get tools() {
      return declaration.tools;
    },
  });
}

/** The manifest the platform keeps with each version: every connector a tool uses, and every tool. */
export function manifestOf(declared: Project): ProjectManifest {
  const names = new Set<string>();
  const connectors = new Map<string, ConnectorDeclaration>();
  const tools = declared.tools.map((each) => {
    const name = each.name;
    if (names.has(name)) {
      throw `two tools are named ${name}`;
    }
    names.add(name);
    const uses = each.uses.map((used) => {
      remember(connectors, used);
      return used.id;
    });
    return { name, description: each.description, uses };
  });
  return {
    format: FORMAT,
    connectors: [...connectors.values()].map(connectorManifest),
    tools,
  };
}

/** Adds the endpoint's connector, once, refusing two different connectors with one name. */
function remember(connectors: Map<string, ConnectorDeclaration>, used: Endpoint): void {
  const name = used.connector.name;
  const known = connectors.get(name);
  if (known !== undefined && known !== used.connector) {
    throw `two connectors are named ${name}`;
  }
  connectors.set(name, used.connector);
}

function connectorManifest(declared: ConnectorDeclaration): ConnectorManifest {
  const endpoints = Object.entries(declared.endpoints).map(([name, endpoint]) => {
    const facts = Object.entries(endpoint.facts ?? {}).map(([fact, where]) => [
      fact,
      { in: where.in },
    ]);
    const manifest = {
      method: endpoint.method,
      path: endpoint.path,
      effect: endpoint.effect,
      facts: Object.fromEntries(facts),
    };
    return [name, manifest];
  });
  return {
    name: declared.name,
    host: declared.host,
    credential: { kind: declared.credential.kind },
    endpoints: Object.fromEntries(endpoints),
  };
}
