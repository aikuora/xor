// A project: the tools it deploys and its agents. Connectors are found through each tool's `uses`,
// models through each agent and providers through each model, so what nothing listed uses is not
// deployed.

import { toJSONSchema } from "zod/mini";

import { agentsManifest } from "./agent.ts";
import type { Agent } from "./agent.ts";
import type { ConnectorDeclaration } from "./connector.ts";
import type {
  Connector as ConnectorManifest,
  ProjectManifest,
  Tool as ToolManifest,
} from "./generated/project.ts";
import { once } from "./names.ts";
import type { Tool } from "./tool.ts";

/** The project format this SDK writes: the major of `project.schema.json`'s `x-version`. */
export const FORMAT = 1;

/** A project as the builder writes it, the default export of its entry file. */
export interface Project {
  readonly tools: readonly Tool[];
  readonly agents?: readonly Agent[];
}

/** Declares a project. Its tools and agents are read when the platform asks for the manifest or a run. */
export function project(declaration: Project): Project {
  return Object.freeze({
    get tools() {
      return declaration.tools;
    },
    get agents() {
      return declaration.agents ?? [];
    },
  });
}

/**
 * The manifest the platform keeps with each version: every connector a tool uses, every tool with
 * its input as JSON Schema, and every agent with the models and providers it runs on.
 */
export function manifestOf(declared: Project): ProjectManifest {
  const listed = new Map<string, Tool>();
  const connectors = new Map<string, ConnectorDeclaration>();
  const tools = declared.tools.map((each) => {
    const name = each.name;
    if (listed.has(name)) {
      throw `two tools are named ${name}`;
    }
    listed.set(name, each);
    const uses = each.uses.map((used) => {
      once(connectors, "connectors", used.connector);
      return used.id;
    });
    return toolManifest(each, uses);
  });
  return {
    format: FORMAT,
    connectors: [...connectors.values()].map(connectorManifest),
    tools,
    ...agentsManifest(declared.agents ?? [], listed),
  };
}

/** A tool with its input as the JSON Schema a model writes it by (Draft 2020-12). */
function toolManifest(declared: Tool, uses: string[]): ToolManifest {
  const name = declared.name;
  try {
    const input = toJSONSchema(declared.input, { io: "input" });
    return { name, description: declared.description, uses, input };
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    throw `the input of ${name} cannot be written as JSON Schema: ${reason}`;
  }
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
