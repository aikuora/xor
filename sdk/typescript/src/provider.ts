// What a model provider declares: a name the project chooses and the API it speaks. Its address is
// the kind's own or the operator's, never the project's, and a project admin enters its key.

import type { ProviderKind } from "./generated/project.ts";

export type { ProviderKind };

/** A model provider as the builder writes it. */
export interface ProviderDeclaration {
  readonly name: string;
  readonly kind: ProviderKind;
}

/** A declared model provider, which a model refers to by object. */
export interface Provider {
  readonly name: string;
  readonly kind: ProviderKind;
}

/** Declares a model provider. Its fields are read only when the platform asks for the manifest. */
export function provider(declaration: ProviderDeclaration): Provider {
  return Object.freeze({
    get name() {
      return declaration.name;
    },
    get kind() {
      return declaration.kind;
    },
  });
}
