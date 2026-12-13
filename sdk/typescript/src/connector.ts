// What a connector declares: where its tools may call and which kind of credential the tenant
// admin enters for it. The words a declaration may use come from the project format itself.

import type {
  CredentialKind,
  Endpoint as EndpointManifest,
  Fact as FactManifest,
  Method,
} from "./generated/project.ts";

export type { CredentialKind, Method };
/** The builder's proposal of whether an endpoint reads or writes; the tenant admin decides. */
export type Effect = EndpointManifest["effect"];
/** Where a fact's value travels in the call. */
export type Travel = FactManifest["in"];

/** A value of a call that approvals show and rules read, and where it travels. */
export interface Fact {
  readonly in: Travel;
}

/** One call a connector allows: its method, path, effect and facts. */
export interface EndpointDeclaration {
  readonly method: Method;
  readonly path: string;
  readonly effect: Effect;
  readonly facts?: Readonly<Record<string, Fact>>;
}

/** A connector as the builder writes it. */
export interface ConnectorDeclaration<
  N extends string = string,
  E extends Readonly<Record<string, EndpointDeclaration>> = Readonly<
    Record<string, EndpointDeclaration>
  >,
> {
  readonly name: N;
  readonly host: string;
  readonly credential: { readonly kind: CredentialKind };
  readonly endpoints: E;
}

/**
 * A reference to one endpoint, which a tool lists in `uses` and passes to `call`. Its `id` is
 * `<connector>.<endpoint>`, the name the tool interface calls it by, so two endpoints are never
 * the same type.
 */
export interface Endpoint<
  I extends string = string,
  D extends EndpointDeclaration = EndpointDeclaration,
> {
  readonly id: I;
  readonly declaration: D;
  readonly connector: ConnectorDeclaration;
}

/** A connector: one reference per endpoint, by the endpoint's name. */
export type Connector<N extends string, E extends Readonly<Record<string, EndpointDeclaration>>> = {
  readonly [K in keyof E & string]: Endpoint<`${N}.${K}`, E[K]>;
};

/**
 * Declares a connector. Only its endpoints' names are read now, since each needs its reference;
 * the rest is read when the platform asks for the manifest.
 */
export function connector<
  const N extends string,
  const E extends Readonly<Record<string, EndpointDeclaration>>,
>(declaration: ConnectorDeclaration<N, E>): Connector<N, E> {
  const references: Record<string, Endpoint> = {};
  for (const name of Object.keys(declaration.endpoints)) {
    references[name] = Object.freeze({
      get id() {
        return `${declaration.name}.${name}`;
      },
      get declaration() {
        return declaration.endpoints[name];
      },
      connector: declaration,
    });
  }
  const frozen = Object.freeze(references);
  if (!isConnectorOf(frozen, declaration)) {
    throw `connector ${declaration.name} lost an endpoint while it was declared`;
  }
  return frozen;
}

/** Whether `references` holds, for each endpoint of `declaration`, the reference to it. */
function isConnectorOf<N extends string, E extends Readonly<Record<string, EndpointDeclaration>>>(
  references: Readonly<Record<string, Endpoint>>,
  declaration: ConnectorDeclaration<N, E>,
): references is Connector<N, E> & Readonly<Record<string, Endpoint>> {
  return Object.keys(declaration.endpoints).every((name) => {
    const reference = references[name];
    return (
      reference !== undefined &&
      reference.id === `${declaration.name}.${name}` &&
      reference.declaration === declaration.endpoints[name]
    );
  });
}
