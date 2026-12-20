// What a tool declares: what the AI can call, which endpoints it uses, and the code that does it.

import type { output, ZodMiniType } from "zod/mini";

import type { Endpoint, EndpointDeclaration, Travel } from "./connector.ts";

/** The external system's answer to a call, with any credential already struck from it. */
export interface Answer {
  readonly status: number;
  readonly body: string;
}

/** The names of the facts of `D` that travel in `T`. */
type FactsIn<D extends EndpointDeclaration, T extends Travel> = {
  [K in keyof D["facts"]]: D["facts"][K] extends { in: T } ? K : never;
}[keyof D["facts"]];

/** The values of one call, grouped by where each travels; only declared facts are accepted. */
export type CallRequest<D extends EndpointDeclaration> = {
  readonly [T in Travel as [FactsIn<D, T>] extends [never] ? never : T]?: {
    readonly [K in FactsIn<D, T> & string]?: unknown;
  };
};

/** Sends one call to an endpoint the tool listed in `uses`; any other does not type-check. */
export type Call<U extends Endpoint = Endpoint> = <E extends U>(
  endpoint: E,
  request: CallRequest<E["declaration"]>,
) => Answer;

/** A tool as the builder writes it. */
export interface ToolDeclaration<I extends ZodMiniType, U extends Endpoint> {
  readonly name: string;
  readonly description: string;
  readonly input: I;
  readonly uses: readonly U[];
  readonly run: (input: output<I>, call: Call<U>) => unknown;
}

/** A declared tool, ready to be listed in a project and offered by an agent. */
export interface Tool {
  readonly name: string;
  readonly description: string;
  /** The schema its input is checked against, which the manifest writes as JSON Schema. */
  readonly input: ZodMiniType;
  readonly uses: readonly Endpoint[];
  /** Validates the input, given as JSON, runs the tool and returns its output as JSON. */
  readonly invoke: (input: string, call: Call) => Promise<string>;
}

/**
 * Declares a tool. Its fields are read only when the platform asks for the manifest or runs it,
 * never when the project loads.
 */
export function tool<I extends ZodMiniType, const U extends Endpoint>(
  declaration: ToolDeclaration<I, U>,
): Tool {
  return Object.freeze({
    get name() {
      return declaration.name;
    },
    get description() {
      return declaration.description;
    },
    get input() {
      return declaration.input;
    },
    get uses() {
      return declaration.uses;
    },
    invoke: async (text: string, call: Call) => {
      const parsed = declaration.input.safeParse(parseJson(text));
      if (!parsed.success) {
        const issues = parsed.error.issues.map(
          (issue) => `${issue.path.join(".") || "input"}: ${issue.message}`,
        );
        throw `the input of ${declaration.name} is not valid: ${issues.join("; ")}`;
      }
      const result = await declaration.run(parsed.data, call);
      return JSON.stringify(result ?? null);
    },
  });
}

function parseJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    throw "the input is not JSON";
  }
}
