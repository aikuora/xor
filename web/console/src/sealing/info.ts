// The HPKE `info` of a sealed credential, the bytes `vault` computes again to open it: the
// canonical JSON of `{format, kind, name, project, purpose, ticket}` with its keys in
// lexicographic order and no whitespace, `kind` present only for a model key, each string escaped
// as `JSON.stringify` and `serde_json` both escape it.
import type { ProviderKind } from "../api/generated/platform.ts";

/** The sealed format this console writes; `vault` opens no other. */
export const SEALED_FORMAT = 1;

/**
 * What a key is sealed for: a connector's credential, by the connector's name, or a declared model
 * provider's key, by the provider's name and the kind of API it speaks.
 */
export type KeyTarget =
  | { purpose: "connector"; name: string }
  | { purpose: "model"; name: string; kind: ProviderKind };

export function sealedInfo(project: string, target: KeyTarget, ticket: string): Uint8Array {
  const kind = target.purpose === "model" ? `"kind":${JSON.stringify(target.kind)},` : "";
  const text =
    `{"format":${SEALED_FORMAT},${kind}"name":${JSON.stringify(target.name)},` +
    `"project":${JSON.stringify(project)},"purpose":${JSON.stringify(target.purpose)},` +
    `"ticket":${JSON.stringify(ticket)}}`;
  return new TextEncoder().encode(text);
}
