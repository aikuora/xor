// The HPKE `info` of a sealed credential, the bytes `vault` computes again to open it: the
// canonical JSON of `{format, project, purpose, name, ticket}` with its keys in lexicographic order
// and no whitespace, each string escaped as `JSON.stringify` and `serde_json` both escape it.

/** The sealed format this console writes; `vault` opens no other. */
export const SEALED_FORMAT = 1;

/** What a sealed credential is for: the console only ever seals a connector's. */
export const CONNECTOR_PURPOSE = "connector";

export function sealedInfo(project: string, name: string, ticket: string): Uint8Array {
  const text =
    `{"format":${SEALED_FORMAT},"name":${JSON.stringify(name)},` +
    `"project":${JSON.stringify(project)},"purpose":${JSON.stringify(CONNECTOR_PURPOSE)},` +
    `"ticket":${JSON.stringify(ticket)}}`;
  return new TextEncoder().encode(text);
}
