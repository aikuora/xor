// What a model declares: the provider it runs on, by object, its id there, how much it reasons and
// the most tokens it writes per call. A project may declare one id several times, each its own name.

import type { Reasoning } from "./generated/project.ts";
import type { Provider } from "./provider.ts";

export type { Reasoning };

/** A model as the builder writes it; without `output`, the platform gives it 8,192 tokens. */
export interface ModelDeclaration {
  readonly name: string;
  readonly provider: Provider;
  readonly id: string;
  readonly reasoning?: Reasoning;
  readonly output?: number;
}

/** A declared model, which an agent refers to by object. */
export interface Model {
  readonly name: string;
  readonly provider: Provider;
  readonly id: string;
  readonly reasoning: Reasoning | undefined;
  readonly output: number | undefined;
}

/** Declares a model. Its fields are read only when the platform asks for the manifest. */
export function model(declaration: ModelDeclaration): Model {
  return Object.freeze({
    get name() {
      return declaration.name;
    },
    get provider() {
      return declaration.provider;
    },
    get id() {
      return declaration.id;
    },
    get reasoning() {
      return declaration.reasoning;
    },
    get output() {
      return declaration.output;
    },
  });
}
