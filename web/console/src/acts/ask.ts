// Asking for an act: the platform answers with the sign-in to make for it, the act is kept for the
// way back, and the browser leaves for the provider, which asks the person to sign in again.
import { failure } from "../api/answers.ts";
import { askAct } from "../api/generated/platform.ts";
import type { Act, ActRequest } from "../api/generated/platform.ts";
import type { AppAt } from "../apps/apps.ts";
import type { KeyTarget } from "../sealing/info.ts";
import { keepAct } from "./pending.ts";
import type { PendingAct } from "./pending.ts";

type KeyActKind = Extract<ActRequest["kind"], "enter_credential" | "revoke_credential">;

/**
 * The request for entering or revoking `target`'s key: a connector's names the connector, as it
 * always has, and a model provider's names the purpose `model` and the provider's name and kind.
 */
export function keyActRequest(kind: KeyActKind, target: KeyTarget): ActRequest {
  if (target.purpose === "connector") return { kind, connector: target.name };
  return { kind, purpose: "model", provider: { name: target.name, kind: target.kind } };
}

type AppActKind = Extract<ActRequest["kind"], "add_app" | "remove_app">;

/** The request for adding or removing `app`, by its issuer and its client id there. */
export function appActRequest(kind: AppActKind, app: AppAt): ActRequest {
  return { kind, app: { issuer: app.issuer, client_id: app.clientId } };
}

/** The pending act of adding or removing the app the request names. */
function appPending(request: ActRequest, kind: AppActKind, id: string): PendingAct | null {
  const app = request.app ?? null;
  return app === null ? null : { kind, id, app: { issuer: app.issuer, clientId: app.client_id } };
}

/** What a key act's request is about, read back from the request itself. */
function targetOf(request: ActRequest): KeyTarget | null {
  if (request.purpose === "model") {
    const provider = request.provider ?? null;
    return provider === null
      ? null
      : { purpose: "model", name: provider.name, kind: provider.kind };
  }
  const connector = request.connector ?? null;
  return connector === null ? null : { purpose: "connector", name: connector };
}

export interface Leaving {
  storage: Storage;
  go: (address: string) => void;
}

/** The pending act an answered act stands for. */
export function pendingOf(request: ActRequest, act: Act, version: number): PendingAct | null {
  if (act.kind === "approve_changes") return { kind: "approve_changes", id: act.id, version };
  if (act.kind === "add_app" || act.kind === "remove_app") {
    return appPending(request, act.kind, act.id);
  }
  const target = targetOf(request);
  if (target === null) return null;
  if (act.kind === "revoke_credential") return { kind: "revoke_credential", id: act.id, target };
  if (act.key === null || act.public_key === null || act.ticket === null) return null;
  return {
    kind: "enter_credential",
    id: act.id,
    target,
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
