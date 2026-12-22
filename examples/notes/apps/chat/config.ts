// Where the chat talks to: the platform's address, the project's id and the agent, each from its
// option or else its environment variable.
import { parseArgs } from "node:util";

/** The agent the chat talks to when neither `--agent` nor `XOR_AGENT` names one. */
const DEFAULT_AGENT = "assistant";

export const USAGE = `Usage: pnpm start --platform <address> --project <id> [--agent <name>]
  --platform  the platform's address, or XOR_PLATFORM
  --project   the project's id, as xor projects create printed it, or XOR_PROJECT
  --agent     the agent to talk to, or XOR_AGENT; ${DEFAULT_AGENT} by default`;

export interface Config {
  readonly platform: string;
  readonly project: string;
  readonly agent: string;
}

/** The options given, or why they could not be read. */
function options(args: readonly string[]): Partial<Record<keyof Config, string>> | string {
  try {
    // `pnpm start -- --platform ...` passes the `--` on.
    const given = args[0] === "--" ? args.slice(1) : args;
    const { values } = parseArgs({
      args: [...given],
      options: {
        platform: { type: "string" },
        project: { type: "string" },
        agent: { type: "string" },
      },
    });
    return values;
  } catch (error) {
    return error instanceof Error ? error.message : String(error);
  }
}

/** The chat's configuration from its arguments and environment; why it is missing, otherwise. */
export function configuration(
  args: readonly string[],
  environment: Readonly<Record<string, string | undefined>>,
): Config | string {
  const given = options(args);
  if (typeof given === "string") {
    return given;
  }
  const platform = given.platform ?? environment.XOR_PLATFORM;
  const project = given.project ?? environment.XOR_PROJECT;
  if (!platform) {
    return "the platform's address is missing";
  }
  if (!project) {
    return "the project's id is missing";
  }
  return { platform, project, agent: given.agent ?? environment.XOR_AGENT ?? DEFAULT_AGENT };
}
