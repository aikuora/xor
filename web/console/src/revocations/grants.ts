// The Grants a project admin revoked from this tab, kept in its `sessionStorage` by their
// revocations' ids, so a page read again still follows each one until it is confirmed.
import { failure } from "../api/answers.ts";
import { revokeGrant } from "../api/generated/platform.ts";

export interface RevokedGrant {
  revocation: string;
  tool: string;
  connector: string;
}

const storageKey = (project: string): string => `xor-console:revoked-grants:${project}`;

function isRevoked(value: unknown): value is RevokedGrant {
  if (typeof value !== "object" || value === null) return false;
  return ["revocation", "tool", "connector"].every(
    (name) => typeof Reflect.get(value, name) === "string",
  );
}

export function revokedGrants(storage: Storage, project: string): RevokedGrant[] {
  let value: unknown;
  try {
    value = JSON.parse(storage.getItem(storageKey(project)) ?? "[]");
  } catch {
    return [];
  }
  return Array.isArray(value) ? value.filter(isRevoked) : [];
}

export function keepRevoked(storage: Storage, project: string, revoked: RevokedGrant): void {
  const kept = revokedGrants(storage, project).filter(
    (each) => each.revocation !== revoked.revocation,
  );
  storage.setItem(storageKey(project), JSON.stringify([...kept, revoked]));
}

export function forgetRevoked(storage: Storage, project: string, revocation: string): void {
  const kept = revokedGrants(storage, project).filter((each) => each.revocation !== revocation);
  storage.setItem(storageKey(project), JSON.stringify(kept));
}

/** Revokes Grant `grant`, which needs no new sign-in, and keeps its revocation to follow. */
export async function revokeAction(
  storage: Storage,
  project: string,
  grant: string,
  tool: string,
  connector: string,
): Promise<RevokedGrant> {
  const answer = await revokeGrant(project, grant, {});
  if (answer.status !== 200) throw failure(answer);
  const revoked = { revocation: answer.data.id, tool, connector };
  keepRevoked(storage, project, revoked);
  return revoked;
}
