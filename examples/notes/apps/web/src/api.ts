// What the pages ask the app's own server, the only one the browser reaches, with the app's
// cookie: who is signed in, a message to the assistant, where a write's approval stands and its
// answer, and signing out. The browser never holds a token; the server acts with the person's
// platform token on its side.
import { approvalFrom } from "@aikuora/xor/client";
import type { Approval } from "@aikuora/xor/client";

import type { Person } from "./chat/conversation.ts";

/** Who is signed in, if anyone, and the provider's name for the sign-in button. */
export interface Signed {
  readonly provider: string;
  readonly person: Person | null;
}

/** What became of a message: kept, or why not. */
export type Delivery = "sent" | "signed_out" | "not_set_up" | "turn_under_way" | "unreachable";

const JSON_BODY = { "content-type": "application/json" };

function fieldOf(value: unknown, name: string): unknown {
  return typeof value === "object" && value !== null ? Reflect.get(value, name) : undefined;
}

/** Who is signed in to the app; it throws when the app's server cannot be reached. */
export async function signedIn(): Promise<Signed> {
  const answer = await fetch("/api/me", { cache: "no-store" });
  const body: unknown = await answer.json();
  const provider = fieldOf(body, "provider");
  const email = fieldOf(fieldOf(body, "person"), "email");
  if (!answer.ok || typeof provider !== "string") {
    throw new Error(`the app's server answered ${answer.status}`);
  }
  return { provider, person: typeof email === "string" ? { email } : null };
}

const DELIVERIES: Readonly<Record<number, Delivery>> = {
  202: "sent",
  401: "signed_out",
  409: "turn_under_way",
  503: "not_set_up",
};

/** Sends `text` to the assistant by the id `id`, the same when it is sent again. */
export async function send(id: string, text: string): Promise<Delivery> {
  try {
    const body = JSON.stringify({ id, text });
    const answer = await fetch("/api/messages", { method: "POST", headers: JSON_BODY, body });
    return DELIVERIES[answer.status] ?? "unreachable";
  } catch {
    return "unreachable";
  }
}

/** What became of an answer: taken, with the approval as it then stands, or why not. */
export type Answered =
  | { readonly kind: "answered"; readonly approval: Approval }
  | { readonly kind: "not_answerable" | "signed_out" | "unreachable" };

const approvalPath = (id: string) => `/api/approvals/${encodeURIComponent(id)}`;

/** Where the approval `id` stands, with the tree it is shown in; none when it cannot be read. */
export async function approvalOf(id: string): Promise<Approval | undefined> {
  try {
    const answer = await fetch(approvalPath(id), { cache: "no-store" });
    return answer.ok ? approvalFrom(await answer.json()) : undefined;
  } catch {
    return undefined;
  }
}

/** Answers the approval `id` with the action node `node` of the tree of version `version`. */
export async function answerOf(id: string, node: string, version: number): Promise<Answered> {
  try {
    const body = JSON.stringify({ node, tree_version: version });
    const path = `${approvalPath(id)}/answer`;
    const answer = await fetch(path, { method: "POST", headers: JSON_BODY, body });
    if (answer.status === 409) return { kind: "not_answerable" };
    if (answer.status === 401) return { kind: "signed_out" };
    const approval = answer.ok ? approvalFrom(await answer.json()) : undefined;
    return approval === undefined ? { kind: "unreachable" } : { kind: "answered", approval };
  } catch {
    return { kind: "unreachable" };
  }
}

/** Signs the person out of the app, and out of the platform with every token of theirs. */
export async function signOut(): Promise<void> {
  await fetch("/sign-out", { method: "POST" });
}
