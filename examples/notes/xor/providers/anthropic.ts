// The model provider the agent runs on: Anthropic's Messages API, at its own address. A project
// admin enters its key in console; the project never holds it.
import { provider } from "@aikuora/xor";

export const anthropic = provider({ name: "anthropic", kind: "anthropic" });
