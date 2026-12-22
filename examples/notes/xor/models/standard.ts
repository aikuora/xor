// The model the agent runs on, by its id at Anthropic; the name is the project's own.
import { model } from "@aikuora/xor";

import { anthropic } from "../providers/anthropic.ts";

/** Anthropic's model id for Claude Opus 5.5. */
const CLAUDE_OPUS = "claude-opus-5-5";

export const standard = model({ name: "standard", provider: anthropic, id: CLAUDE_OPUS });
