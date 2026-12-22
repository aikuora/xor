// The chat as the session's events build it, from the frames the app's server relays: what the
// person and the assistant said, the answer the model is writing as its pieces arrive, a person's
// message before the platform kept it or once it could not reach it, each write the assistant
// asked to make with where its approval stands, and whether a turn is under way. Every frame is
// checked before it is read, and one of a kind the chat does not draw changes nothing.
import type {
  Approval,
  ApprovalState,
  SessionEvent,
  SessionEventKind,
  Streamed,
} from "@aikuora/xor/client";

import type { Answer, Asked, Entry, Said } from "./conversation.ts";

type Kind<K extends SessionEventKind["type"]> = Extract<SessionEventKind, { type: K }>;
type Reason = Kind<"turn_ended">["reason"];

/** What the assistant says when its turn ended without its answer, by why. */
export const STOPPED: Readonly<Record<Exclude<Reason, "answered">, string>> = {
  too_many_answers: "I stopped before finishing: this answer took more steps than I may take.",
  too_many_tool_calls: "I stopped before finishing: I asked for more tools than I may use at once.",
  turn_too_long: "I stopped before finishing: this answer took longer than I may take.",
  output_limit: "I stopped before finishing: my answer grew longer than I may write.",
  key_missing: "I can’t answer yet: the project admin hasn’t entered the model provider’s key.",
  key_revoked: "I can’t answer: the model provider’s key was revoked.",
  provider_failed: "I couldn’t answer: the model provider failed. Try again in a moment.",
  agent_gone: "I can’t answer: I’m no longer part of this project.",
};

export interface Conversation {
  /** What was said and each write asked for, in order. */
  readonly kept: readonly Entry[];
  /** The pieces of the answer being written, by the session step whose attempt wrote them. */
  readonly pieces: ReadonlyMap<string, string>;
  /** The last turn a message started, and the last that ended. */
  readonly started: number;
  readonly ended: number;
  /** The sequence of the last durable event read, so one read again is left out. */
  readonly last: number;
}

export const EMPTY: Conversation = { kept: [], pieces: new Map(), started: 0, ended: 0, last: 0 };

/** The entries the chat draws: what was said and asked, then the answer being written. */
export function entriesOf({ kept, pieces }: Conversation): Entry[] {
  const writing = [...pieces].map(([step, text]): Said => ({
    kind: "said",
    id: `piece-${step}`,
    by: "assistant",
    text,
  }));
  return [...kept, ...writing];
}

/** The answers of a write no one has answered yet, the one under way included. */
const OPEN: ReadonlySet<Answer> = new Set(["waiting", "approving", "rejecting"]);

function isOpen(entry: Entry): entry is Asked {
  return entry.kind === "approval" && OPEN.has(entry.answer);
}

/**
 * Whether the assistant is working on a turn the person started: not while a write it asked for
 * waits for the person's answer, or that answer is under way, which its card shows.
 */
export function isWorking({ kept, started, ended }: Conversation): boolean {
  return started > ended && !kept.some(isOpen);
}

/** The person's message `said`, shown before the platform keeps it. */
export function withSent(conversation: Conversation, said: Said): Conversation {
  const others = conversation.kept.filter((entry) => entry.id !== said.id);
  return { ...conversation, kept: [...others, { ...said, unsent: false }] };
}

/** The person's message `id` marked as one that never reached the app. */
export function withUnsent(conversation: Conversation, id: string): Conversation {
  const kept = conversation.kept.map((entry) =>
    entry.kind === "said" && entry.id === id ? { ...entry, unsent: true } : entry,
  );
  return { ...conversation, kept };
}

/** The conversation with each write asked for passed through `change`. */
function withAsked(conversation: Conversation, change: (asked: Asked) => Asked): Conversation {
  const kept = conversation.kept.map((entry) =>
    entry.kind === "approval" ? change(entry) : entry,
  );
  return { ...conversation, kept };
}

/** Where an approval stands, by the state the approval's route says. */
const STATES: Readonly<Record<ApprovalState, Pick<Asked, "answer" | "ended">>> = {
  pending: { answer: "waiting" },
  approved: { answer: "approved" },
  rejected: { answer: "rejected" },
  expired: { answer: "expired" },
  cancelled: { answer: "expired", ended: "cancelled" },
};

/**
 * The write `approval` stands for, as its route says it stands, with the tree it is shown in now:
 * a pending one stays as the person left it, and one already ended keeps its end, except that a
 * call that failed before the chat knew it was approved failed once approved.
 */
export function withApproval(conversation: Conversation, approval: Approval): Conversation {
  return withAsked(conversation, (asked) => {
    if (asked.id !== approval.id) return asked;
    if (asked.ended === "cancelled" && approval.state === "approved") {
      return { ...asked, answer: "approved", ended: "failed" };
    }
    if (!isOpen(asked)) return asked;
    const now = approval.state === "pending" ? {} : STATES[approval.state];
    return { ...asked, tree: approval.tree, ...now };
  });
}

/** The write `id` being approved or rejected, or waiting again for an answer that never arrived. */
export function withAnswering(
  conversation: Conversation,
  id: string,
  answer: "approving" | "rejecting" | "waiting",
): Conversation {
  return withAsked(conversation, (asked) =>
    asked.id === id && isOpen(asked) ? { ...asked, answer } : asked,
  );
}

function withWaiting(conversation: Conversation, event: Kind<"tool_waiting">): Conversation {
  if (conversation.kept.some((entry) => entry.id === event.approval_id)) return conversation;
  const asked: Asked = {
    kind: "approval",
    id: event.approval_id,
    call: event.tool_call_id,
    tree: event.tree,
    answer: "waiting",
  };
  return { ...conversation, kept: [...conversation.kept, asked] };
}

/** The day of a time not today, as the chat says it: "Dec 23". */
const DAY = new Intl.DateTimeFormat("en-US", { month: "short", day: "numeric" });

/**
 * A time as the chat shows it, by the person's own clock: "14:06" today, "14:05 on Dec 23" on
 * another day, as when an approval expires the day after it was asked for.
 */
export function timeOf(at: string, now = new Date()): string | undefined {
  const date = new Date(at);
  if (Number.isNaN(date.getTime())) return undefined;
  const two = (count: number) => String(count).padStart(2, "0");
  const time = `${two(date.getHours())}:${two(date.getMinutes())}`;
  return date.toDateString() === now.toDateString() ? time : `${time} on ${DAY.format(date)}`;
}

/**
 * The write whose call ended as `result` says, at `at`: sent, or rejected or expired with nothing
 * sent; a call that failed otherwise failed once approved, or was cancelled before any answer.
 */
function resulted(asked: Asked, result: Kind<"tool_result">, at: string): Asked {
  const ended = { ...asked, at: timeOf(at) };
  if (result.state === "succeeded") return { ...ended, answer: "approved" };
  const code = result.error?.code;
  if (code === "rejected" || code === "expired") return { ...ended, answer: code };
  return asked.answer === "approved" || asked.answer === "approving"
    ? { ...ended, answer: "approved", ended: "failed" }
    : { ...ended, answer: "expired", ended: "cancelled" };
}

function withResult(conversation: Conversation, result: Kind<"tool_result">, at: string) {
  return withAsked(conversation, (asked) =>
    asked.call === result.tool_call_id ? resulted(asked, result, at) : asked,
  );
}

function withMessage(conversation: Conversation, id: string, text: string, turn: number) {
  const known = conversation.kept.some((entry) => entry.id === id);
  const said: Said = { kind: "said", id, by: "person", text };
  return {
    ...conversation,
    kept: known
      ? conversation.kept.map((entry) => (entry.id === id ? said : entry))
      : [...conversation.kept, said],
    started: Math.max(conversation.started, turn),
  };
}

function withAnswer(conversation: Conversation, id: string, text: string): Conversation {
  const said: Said = { kind: "said", id, by: "assistant", text };
  return { ...conversation, kept: [...conversation.kept, said], pieces: new Map() };
}

function withPiece(conversation: Conversation, step: string, text: string): Conversation {
  const pieces = new Map(conversation.pieces);
  pieces.set(step, (pieces.get(step) ?? "") + text);
  return { ...conversation, pieces };
}

function withoutPieces(conversation: Conversation, step: string): Conversation {
  const pieces = new Map(conversation.pieces);
  pieces.delete(step);
  return { ...conversation, pieces };
}

function withEnd(conversation: Conversation, seq: number, turn: number, reason: Reason) {
  const ended = { ...conversation, ended: Math.max(conversation.ended, turn), pieces: new Map() };
  return reason === "answered" ? ended : withAnswer(ended, `stopped-${seq}`, STOPPED[reason]);
}

function withEvent(conversation: Conversation, { seq, turn, at, event }: SessionEvent) {
  switch (event.type) {
    case "message":
      return withMessage(conversation, event.id, event.text, turn);
    case "answer":
      return withAnswer(conversation, `answer-${seq}`, event.text);
    case "attempt_dropped":
      return withoutPieces(conversation, event.session_step);
    case "turn_ended":
      return withEnd(conversation, seq, turn, event.reason);
    case "tool_waiting":
      return withWaiting(conversation, event);
    case "tool_result":
      return withResult(conversation, event, at);
    default:
      return conversation;
  }
}

/**
 * The conversation once `streamed` arrived; a durable event at or before the last one read, as when
 * the stream connects again from the start, changes nothing.
 */
export function withStreamed(conversation: Conversation, streamed: Streamed): Conversation {
  if (streamed.type === "text") {
    return withPiece(conversation, streamed.piece.session_step, streamed.piece.text);
  }
  if (streamed.event.seq <= conversation.last) return conversation;
  return { ...withEvent(conversation, streamed.event), last: streamed.event.seq };
}
