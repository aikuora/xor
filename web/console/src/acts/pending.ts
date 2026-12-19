// The act a project admin asked for, kept in this tab's `sessionStorage` while the browser goes to
// the provider to sign in again and comes back to `?act=<id>`: only its id and what it is about,
// and for entering a credential the project's public key, its id and the act's ticket the act
// answered, all of them values the platform hands out to seal with, never the credential.

export type PendingAct =
  | { kind: "approve_changes"; id: string; version: number }
  | {
      kind: "enter_credential";
      id: string;
      connector: string;
      key: string;
      publicKey: string;
      ticket: string;
    }
  | { kind: "revoke_credential"; id: string; connector: string };

const storageKey = (project: string): string => `xor-console:act:${project}`;

type Fields = Record<string, unknown>;

function isFields(value: unknown): value is Fields {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function text(fields: Fields, name: string): string | null {
  const value = fields[name];
  return typeof value === "string" && value.length > 0 ? value : null;
}

function entering(fields: Fields, id: string, connector: string): PendingAct | null {
  const [key, publicKey, ticket] = [
    text(fields, "key"),
    text(fields, "publicKey"),
    text(fields, "ticket"),
  ];
  if (key === null || publicKey === null || ticket === null) return null;
  return { kind: "enter_credential", id, connector, key, publicKey, ticket };
}

/** What `sessionStorage` held, read back only when it is one pending act of the kinds above. */
export function parsePending(fields: Fields): PendingAct | null {
  const id = text(fields, "id");
  if (id === null) return null;
  if (fields.kind === "approve_changes") {
    return typeof fields.version === "number"
      ? { kind: "approve_changes", id, version: fields.version }
      : null;
  }
  const connector = text(fields, "connector");
  if (connector === null) return null;
  if (fields.kind === "revoke_credential") return { kind: "revoke_credential", id, connector };
  return fields.kind === "enter_credential" ? entering(fields, id, connector) : null;
}

export function keepAct(storage: Storage, project: string, act: PendingAct): void {
  storage.setItem(storageKey(project), JSON.stringify(act));
}

/** The pending act `id` of `project`, if this tab asked for it. */
export function pendingAct(storage: Storage, project: string, id: string): PendingAct | null {
  const kept = storage.getItem(storageKey(project));
  if (kept === null) return null;
  let value: unknown;
  try {
    value = JSON.parse(kept);
  } catch {
    return null;
  }
  const act = isFields(value) ? parsePending(value) : null;
  return act?.id === id ? act : null;
}

export function forgetAct(storage: Storage, project: string): void {
  storage.removeItem(storageKey(project));
}
