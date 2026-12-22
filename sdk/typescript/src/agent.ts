// What an agent declares: what it is for, its instructions, the model it runs on and the tools it
// may use, each by object, so a reference to anything undeclared does not type-check.

import type {
  Agent as AgentManifest,
  Model as ModelManifest,
  Provider as ProviderManifest,
} from "./generated/project.ts";
import type { Model } from "./model.ts";
import type { Provider } from "./provider.ts";
import type { Tool } from "./tool.ts";

/** An agent as the builder writes it. */
export interface AgentDeclaration {
  readonly name: string;
  readonly description: string;
  readonly instructions: string;
  readonly model: Model;
  readonly tools: readonly Tool[];
}

/** A declared agent, ready to be listed in a project. */
export interface Agent {
  readonly name: string;
  readonly description: string;
  readonly instructions: string;
  readonly model: Model;
  readonly tools: readonly Tool[];
}

/** Declares an agent. Its fields are read only when the platform asks for the manifest. */
export function agent(declaration: AgentDeclaration): Agent {
  return Object.freeze({
    get name() {
      return declaration.name;
    },
    get description() {
      return declaration.description;
    },
    get instructions() {
      return declaration.instructions;
    },
    get model() {
      return declaration.model;
    },
    get tools() {
      return declaration.tools;
    },
  });
}

/** The agents of a project with the models they run on and those models' providers. */
export interface Agents {
  readonly providers: ProviderManifest[];
  readonly models: ModelManifest[];
  readonly agents: AgentManifest[];
}

/**
 * The manifest's agents, its models found through them and its providers found through those, each
 * declaration once however many refer to it. Two declarations with one name, and a tool the project
 * does not list, are written as they are, since a component's manifest cannot fail with a reason:
 * the platform refuses the version, naming them. A tool offered in place of a listed one of its
 * name is refused here, since the manifest names tools only and could not show the two apart.
 */
export function agentsManifest(
  declared: readonly Agent[],
  listed: ReadonlyMap<string, Tool>,
): Agents {
  const models: Model[] = [];
  const providers: Provider[] = [];
  const agents = declared.map((each) => {
    const used = each.model;
    if (!models.includes(used)) models.push(used);
    if (!providers.includes(used.provider)) providers.push(used.provider);
    const tools = each.tools.map((offered) => {
      const known = listed.get(offered.name);
      if (known !== undefined && known !== offered) {
        throw `two tools are named ${offered.name}`;
      }
      return offered.name;
    });
    const manifest = { name: each.name, description: each.description };
    return { ...manifest, instructions: each.instructions, model: used.name, tools };
  });
  return {
    providers: providers.map((each) => ({ name: each.name, kind: each.kind })),
    models: models.map(modelManifest),
    agents,
  };
}

function modelManifest(declared: Model): ModelManifest {
  const manifest: ModelManifest = {
    name: declared.name,
    provider: declared.provider.name,
    id: declared.id,
  };
  const { reasoning, output } = declared;
  return {
    ...manifest,
    ...(reasoning === undefined ? {} : { reasoning }),
    ...(output === undefined ? {} : { output }),
  };
}
