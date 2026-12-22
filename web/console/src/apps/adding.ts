// Performing an act that adds an app, once the browser is back from signing in again: the
// platform answers the app's secret this once, which the page holds in its memory alone; or
// refuses the client id, naming why, which the form draws on its field.
import { failure } from "../api/answers.ts";
import { ErrorReason, performAct } from "../api/generated/platform.ts";
import type { Refusal } from "./apps.ts";

const CONFLICT = 409;

/** The two refusals the platform names only once the act is performed. */
export type PerformedRefusal = Extract<Refusal, "taken" | "platform">;

const REFUSALS: Record<ErrorReason, PerformedRefusal> = {
  [ErrorReason.app_listed]: "taken",
  [ErrorReason.platform_client]: "platform",
};

/** The app added, with its secret, or why the platform refused its client id. */
export type Added = { secret: string } | { refused: PerformedRefusal };

/**
 * Adds the app the act `id` of `project` is about. A refusal that names no reason, as when the
 * act was already performed, is a failure like any other act's.
 */
export async function addApp(project: string, id: string): Promise<Added> {
  const answer = await performAct(project, id, {});
  if (answer.status === CONFLICT && answer.data.reason !== undefined) {
    return { refused: REFUSALS[answer.data.reason] };
  }
  if (answer.status !== 200) throw failure(answer);
  const secret = answer.data.secret ?? null;
  if (secret === null) throw new Error("the platform added the app without its secret");
  return { secret };
}
