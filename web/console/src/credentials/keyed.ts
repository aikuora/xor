// Where each key lives in the console, whether a connector's or a model provider's: its page, the
// page it is shown on once sealed, and the act that enters it, so both go through the same screens.
import type { Asking } from "../acts/confirm.tsx";
import { keyActRequest } from "../acts/ask.ts";
import type { Governed } from "../project/context.ts";
import { systemKey } from "../project/model.ts";
import type { Keyed } from "../project/model.ts";
import type { KeyTarget } from "../sealing/info.ts";

/** An address in the console, as a link takes it. */
export interface Address {
  to: string;
  params: Record<string, string>;
  search?: Record<string, string>;
}

/** The key `target` stands for, if the project has it. */
export function keyedOf(
  governed: Pick<Governed, "systems" | "models">,
  target: KeyTarget,
): Keyed | undefined {
  if (target.purpose === "connector") {
    const system = governed.systems.find((each) => each.name === target.name);
    return system === undefined ? undefined : systemKey(system);
  }
  return governed.models.find(
    (each) => each.target.name === target.name && each.target.kind === target.kind,
  );
}

/** The page a key is entered, replaced and revoked on: its system's, or its model provider's. */
export function keyPageOf(project: string, target: KeyTarget): Address {
  return target.purpose === "connector"
    ? { to: "/$project/systems/$connector", params: { project, connector: target.name } }
    : { to: "/$project/models/$provider", params: { project, provider: target.name } };
}

/** The page a key is shown on once sealed. */
export function sealedPageOf(project: string, target: KeyTarget): Address {
  return target.purpose === "connector"
    ? { to: "/$project/systems/$connector/sealed", params: { project, connector: target.name } }
    : { to: "/$project/models/$provider/sealed", params: { project, provider: target.name } };
}

/** Entering `target`'s key, as "Confirm it's you" asks for it. */
export function entering(target: KeyTarget): Asking {
  return {
    purpose: `To enter ${target.name}’s key`,
    request: keyActRequest("enter_credential", target),
  };
}
