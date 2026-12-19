// A system's state as its page and its card say it: one status and its words, and the sentence
// under its name.
import type { StatusValue } from "@aikuora/ui";

import type { System } from "../project/model.ts";
import { counted } from "../project/words.ts";

export function stateOf(system: System): { status: StatusValue; label: string } {
  if (system.keyState === "revoked" && system.actions.length > 0)
    return { status: "failure", label: "No key" };
  if (system.waiting.length > 0)
    return {
      status: "waiting",
      label: `${counted(system.waiting.length, "action")} wait${system.waiting.length === 1 ? "s" : ""}`,
    };
  if (system.actions.length === 0) return { status: "neutral", label: "Nothing approved" };
  return system.keyState === "live"
    ? { status: "success", label: "Live" }
    : { status: "failure", label: "No key" };
}

export function leadOf(project: string, system: System): string {
  const tools = system.actions.length;
  if (tools === 0 && system.waiting.length > 0)
    return `${project}’s AI asks to reach ${system.name}. It can’t until you approve.`;
  if (tools === 0) return `Nothing lets ${project}’s AI reach ${system.name} now.`;
  if (system.keyState !== "live")
    return `${project}’s AI can’t reach ${system.name}: it has no key.`;
  return `${project}’s AI may use ${counted(tools, "action")} in ${system.name}, with the key Xor holds.`;
}
