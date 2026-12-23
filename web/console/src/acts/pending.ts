// The act a project admin asked for, kept in this tab's `sessionStorage` while the browser goes to
// the provider to sign in again and comes back to `?act=<id>`: only its id and what it is about,
// and for entering a key the project's public key, its id and the act's ticket the act answered,
// all of them values the platform hands out to seal with, never the key.
import { ProviderKind } from "../api/generated/platform.ts";
import type { AppAt } from "../apps/apps.ts";
import type { KeyTarget } from "../sealing/info.ts";

export type PendingAct =
  | { kind: "approve_changes"; id: string; version: number }
  | {
      kind: "enter_credential";
      id: string;
      target: KeyTarget;
      key: string;
      publicKey: string;
      ticket: string;
    }
  | { kind: "revoke_credential"; id: string; target: KeyTarget }
  | { kind: "add_app"; id: string; app: AppAt }
  | { kind: "remove_app"; id: string; app: AppAt };

type AppActKind = "add_app" | "remove_app";

const storageKey = (project: string): string => `xor-console:act:${project}`;

type Fields = Record<string, unknown>;

function isFields(value: unknown): value is Fields {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function text(fields: Fields, name: string): string | null {
  const value = fields[name];
  return typeof value === "string" && value.length > 0 ? value : null;
}

const KINDS: readonly string[] = Object.values(ProviderKind);

const isKind = (value: unknown): value is ProviderKind =>
  typeof value === "string" && KINDS.includes(value);

/** What a kept key act is about: a connector by its name, or a model provider by name and kind. */
function targetOf(value: unknown): KeyTarget | null {
  if (!isFields(value)) return null;
  const name = text(value, "name");
  if (name === null) return null;
  if (value.purpose === "connector") return { purpose: "connector", name };
  if (value.purpose === "model" && isKind(value.kind)) {
    return { purpose: "model", name, kind: value.kind };
  }
  return null;
}

/** A kept app act: its app, by its issuer and client id there. */
function appAct(kind: AppActKind, id: string, value: unknown): PendingAct | null {
  if (!isFields(value)) return null;
  const [issuer, clientId] = [text(value, "issuer"), text(value, "clientId")];
  return issuer === null || clientId === null ? null : { kind, id, app: { issuer, clientId } };
}

function entering(fields: Fields, id: string, target: KeyTarget): PendingAct | null {
  const [key, publicKey, ticket] = [
    text(fields, "key"),
    text(fields, "publicKey"),
    text(fields, "ticket"),
  ];
  if (key === null || publicKey === null || ticket === null) return null;
  return { kind: "enter_credential", id, target, key, publicKey, ticket };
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
  if (fields.kind === "add_app" || fields.kind === "remove_app") {
    return appAct(fields.kind, id, fields.app);
  }
  const target = targetOf(fields.target);
  if (target === null) return null;
  if (fields.kind === "revoke_credential") return { kind: "revoke_credential", id, target };
  return fields.kind === "enter_credential" ? entering(fields, id, target) : null;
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
