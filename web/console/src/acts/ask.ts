// Asking for an act: the platform answers with the sign-in to make for it, the act is kept for the
// way back, and the browser leaves for the provider, which asks the person to sign in again.
import { failure } from "../api/answers.ts";
import { askAct } from "../api/generated/platform.ts";
import type { Act, ActRequest } from "../api/generated/platform.ts";
import { keepAct } from "./pending.ts";
import type { PendingAct } from "./pending.ts";

export interface Leaving {
  storage: Storage;
  go: (address: string) => void;
}

/** The pending act an answered act stands for. */
export function pendingOf(request: ActRequest, act: Act, version: number): PendingAct | null {
  const connector = request.connector ?? null;
  if (act.kind === "approve_changes") return { kind: "approve_changes", id: act.id, version };
  if (connector === null) return null;
  if (act.kind === "revoke_credential") return { kind: "revoke_credential", id: act.id, connector };
  if (act.key === null || act.public_key === null || act.ticket === null) return null;
  return {
    kind: "enter_credential",
    id: act.id,
    connector,
    key: act.key,
    publicKey: act.public_key,
    ticket: act.ticket,
  };
}

/** Asks for `request` in `project`, keeps it, and leaves for the provider's sign-in. */
export async function askAndSignIn(
  project: string,
  request: ActRequest,
  version: number,
  leaving: Leaving,
): Promise<void> {
  const answer = await askAct(project, request);
  if (answer.status !== 201) throw failure(answer);
  const pending = pendingOf(request, answer.data, version);
  if (pending === null) throw new Error("the platform answered an act console cannot follow");
  keepAct(leaving.storage, project, pending);
  leaving.go(answer.data.authorization_url);
}

/** This tab's way out to the provider. */
export const browserLeaving = (): Leaving => ({
  storage: window.sessionStorage,
  go: (address) => window.location.assign(address),
});
