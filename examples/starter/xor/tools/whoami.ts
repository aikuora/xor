// Takes no input, reads the account the credential belongs to, and returns its login. GitHub
// answers 401 until the project admin enters the credential in the console.
import { tool } from "@aikuora/xor";
import { z } from "zod/mini";

import { github } from "../connectors/github.ts";

const OK = 200;

export const whoami = tool({
  name: "whoami",
  description: "Tells which GitHub account the project's credential belongs to",
  input: z.object({}),
  uses: [github.user],
  run: async (_input, call) => {
    const answer = call(github.user, {});
    if (answer.status !== OK) {
      throw `GitHub answered ${answer.status}`;
    }
    let account: unknown;
    try {
      account = JSON.parse(answer.body);
    } catch {
      throw "GitHub's answer is not JSON";
    }
    if (typeof account !== "object" || account === null || !("login" in account)) {
      throw "GitHub's answer names no account";
    }
    return { login: account.login };
  },
});
