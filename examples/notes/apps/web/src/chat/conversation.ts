// What the chat shows, as the app's server relays it from the session: what the person and the
// assistant said, and each write the assistant asked to make, with where its answer stands.
import type { InterfaceTree } from "@aikuora/xor/react";

/** Who is signed in, as their provider names them. */
export interface Person {
  email: string;
}

/** A message, the person's or the assistant's; a person's that never reached the app is unsent. */
export interface Said {
  kind: "said";
  id: string;
  by: "person" | "assistant";
  text: string;
  unsent?: boolean;
}

/**
 * Where an approval stands: waiting for the person, being approved or rejected, or answered,
 * approved or rejected, or expired with no answer.
 */
export type Answer = "waiting" | "approving" | "rejecting" | "approved" | "rejected" | "expired";

/**
 * How a write ended other than as its answer says: its call failed once approved, or it was
 * cancelled before anyone answered, as when its access was revoked, which closes it as expired.
 */
export type Ended = "failed" | "cancelled";

/** A write the assistant asked to make, shown as the platform's tree of its exact effect. */
export interface Asked {
  kind: "approval";
  /** The approval's id. */
  id: string;
  /** The session step of the tool call that waits on it. */
  call: string;
  tree: InterfaceTree;
  answer: Answer;
  /** When it was answered or expired, as the app shows a time: "14:06". */
  at?: string;
  ended?: Ended;
}

export type Entry = Said | Asked;
