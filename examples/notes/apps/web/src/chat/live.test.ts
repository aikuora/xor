// The chat as the session's events build it: the person's message shown before the platform keeps
// it and marked when it could not reach it, the answer growing from its pieces then kept whole, a
// dropped attempt's pieces gone, a turn under way until it ends, why a turn ended without its
// answer, each write asked for with where its approval stands, from the events and from its route,
// and every event read once even when the stream starts again from the beginning.
import { describe, expect, it } from "vite-plus/test";

import type { Approval, ApprovalState, Streamed } from "@aikuora/xor/client";

import { addNote } from "../approval/testing.ts";
import type { Asked } from "./conversation.ts";
import { streamedOf } from "./frames.ts";
import {
  EMPTY,
  STOPPED,
  entriesOf,
  isWorking,
  timeOf,
  withAnswering,
  withApproval,
  withSent,
  withStreamed,
  withUnsent,
} from "./live.ts";
import type { Conversation } from "./live.ts";

const AT = "2026-12-22T10:00:00Z";
const MESSAGE = "7d2b8c1e-4f3a-4b6d-9e1f-2a3b4c5d6e7f";

function event(seq: number, turn: number, kind: Record<string, unknown>): string {
  return JSON.stringify({ type: "event", event: { seq, turn, at: AT, event: kind } });
}

function piece(step: string, text: string): string {
  return JSON.stringify({ type: "text", piece: { session_step: step, text } });
}

function read(frames: string[], from: Conversation = EMPTY): Conversation {
  return frames.reduce((conversation, data) => {
    const streamed: Streamed | undefined = streamedOf(data);
    return streamed === undefined ? conversation : withStreamed(conversation, streamed);
  }, from);
}

const shown = (conversation: Conversation) =>
  entriesOf(conversation).map((entry) =>
    entry.kind === "said" ? `${entry.by}: ${entry.text}` : entry.id,
  );

describe("the chat", () => {
  it("shows the person's message at once, kept once the platform keeps it", () => {
    const sent = withSent(EMPTY, {
      kind: "said",
      id: MESSAGE,
      by: "person",
      text: "add a note hello",
    });
    expect(shown(sent)).toEqual(["person: add a note hello"]);
    expect(isWorking(sent)).toBe(false);
    const keptOnce = read(
      [event(1, 1, { type: "message", id: MESSAGE, text: "add a note hello" })],
      sent,
    );
    expect(shown(keptOnce)).toEqual(["person: add a note hello"]);
    expect(isWorking(keptOnce)).toBe(true);
  });

  it("marks a message that could not reach the assistant, and clears the mark when sent again", () => {
    const said = { kind: "said" as const, id: MESSAGE, by: "person" as const, text: "hi" };
    const unsent = withUnsent(withSent(EMPTY, said), MESSAGE);
    expect(entriesOf(unsent)).toEqual([{ ...said, unsent: true }]);
    expect(entriesOf(withSent(unsent, said))).toEqual([{ ...said, unsent: false }]);
  });

  it("grows the answer from its pieces, drops a dropped attempt's, and keeps the whole answer", () => {
    const writing = read([
      event(1, 1, { type: "message", id: MESSAGE, text: "hi" }),
      piece("a", "Hel"),
      piece("b", "Gone"),
      piece("a", "lo"),
      event(2, 1, { type: "attempt_dropped", session_step: "b" }),
    ]);
    expect(shown(writing)).toEqual(["person: hi", "assistant: Hello"]);
    const answered = read(
      [event(3, 1, { type: "answer", text: "Hello.", finish: "stop" })],
      writing,
    );
    expect(shown(answered)).toEqual(["person: hi", "assistant: Hello."]);
    const ended = read([event(4, 1, { type: "turn_ended", reason: "answered" })], answered);
    expect(isWorking(ended)).toBe(false);
    expect(shown(ended)).toEqual(["person: hi", "assistant: Hello."]);
  });

  it("says why a turn ended without its answer", () => {
    const ended = read([
      event(1, 1, { type: "message", id: MESSAGE, text: "hi" }),
      event(2, 1, { type: "turn_ended", reason: "key_missing", code: null }),
    ]);
    expect(shown(ended)).toEqual(["person: hi", `assistant: ${STOPPED.key_missing}`]);
  });

  it("reads each event once, even when the stream starts again from the beginning", () => {
    const frames = [
      event(1, 1, { type: "message", id: MESSAGE, text: "hi" }),
      event(2, 1, { type: "answer", text: "Hello.", finish: "stop" }),
    ];
    expect(shown(read([...frames, ...frames]))).toEqual(["person: hi", "assistant: Hello."]);
  });
});

describe("a frame of the relay", () => {
  it("is left out when it is not JSON, of an unknown kind, or missing a field its kind needs", () => {
    for (const data of [
      "not json",
      "[]",
      JSON.stringify({ type: "other" }),
      piece("a", "x").replace('"text":"x"', '"text":1'),
      event(0, 1, { type: "answer", text: "x", finish: "stop" }),
      event(1, 1, { type: "answer", text: "x" }),
      event(1, 1, { type: "turn_ended", reason: "unheard_of" }),
      event(1, 1, { type: "unheard_of" }),
    ]) {
      expect(streamedOf(data)).toBeUndefined();
    }
  });

  it("is rebuilt from the fields it checked, leaving out any other", () => {
    const data = event(1, 1, { type: "message", id: MESSAGE, text: "hi", extra: "<b>x</b>" });
    expect(streamedOf(data)).toEqual({
      type: "event",
      event: { seq: 1, turn: 1, at: AT, event: { type: "message", id: MESSAGE, text: "hi" } },
    });
  });
});

const APPROVAL = "9d8e1b52-3f0a-4c6b-a1e7-7f2d5c3b9e10";
const STEP = "t1/a1/c1";

/** A turn that asked to add a note, waiting for the person's approval. */
const WAITING = [
  event(1, 1, { type: "message", id: MESSAGE, text: "add a note hello" }),
  event(2, 1, {
    type: "tool_call",
    tool_call_id: STEP,
    tool: "add_note",
    input: { text: "hello" },
  }),
  event(3, 1, { type: "tool_waiting", tool_call_id: STEP, approval_id: APPROVAL, tree: addNote() }),
];

function result(seq: number, state: "succeeded" | "failed", code?: string): string {
  const error = code === undefined ? null : { code, parameters: { tool: "add_note" } };
  return event(seq, 1, { type: "tool_result", tool_call_id: STEP, state, error, output: null });
}

/** The approval as its route answers it. */
function approval(state: ApprovalState, version = 1): Approval {
  return { id: APPROVAL, state, tree: addNote({ version }) };
}

/** The one write the conversation holds, as the chat draws it. */
function asked(conversation: Conversation): Pick<Asked, "answer" | "at" | "ended"> | undefined {
  const found = entriesOf(conversation).find((entry) => entry.kind === "approval");
  return found?.kind === "approval"
    ? { answer: found.answer, at: found.at, ended: found.ended }
    : undefined;
}

describe("a write the assistant asks for", () => {
  it("waits for the person where it was asked, while the assistant does not work", () => {
    const waiting = read(WAITING);
    expect(shown(waiting)).toEqual(["person: add a note hello", APPROVAL]);
    expect(asked(waiting)).toEqual({ answer: "waiting", at: undefined, ended: undefined });
    expect(isWorking(waiting)).toBe(false);
    expect(shown(read(WAITING, waiting))).toEqual(["person: add a note hello", APPROVAL]);
  });

  it("is being approved, then approved, then sent at the time the platform kept it", () => {
    const approving = withAnswering(read(WAITING), APPROVAL, "approving");
    expect(asked(approving)?.answer).toBe("approving");
    expect(isWorking(approving)).toBe(false);
    const approved = withApproval(approving, approval("approved"));
    expect(asked(approved)?.answer).toBe("approved");
    expect(isWorking(approved)).toBe(true);
    const sent = read([result(4, "succeeded")], approved);
    expect(asked(sent)).toEqual({ answer: "approved", at: timeOf(AT), ended: undefined });
  });

  it("says when it ended by the person's clock, with the day when it is not today", () => {
    const at = new Date(2026, 11, 23, 14, 5);
    expect(timeOf(at.toISOString(), new Date(2026, 11, 23, 18, 0))).toBe("14:05");
    expect(timeOf(at.toISOString(), new Date(2026, 11, 22, 9, 0))).toBe("14:05 on Dec 23");
    expect(timeOf("not a time")).toBeUndefined();
  });

  it("is being rejected, and waits again when the answer did not reach the platform", () => {
    const rejecting = withAnswering(read(WAITING), APPROVAL, "rejecting");
    expect(asked(rejecting)?.answer).toBe("rejecting");
    expect(isWorking(rejecting)).toBe(false);
    const back = withAnswering(rejecting, APPROVAL, "waiting");
    expect(asked(back)?.answer).toBe("waiting");
  });

  it("ends rejected or expired with nothing sent, as its tool's result says", () => {
    expect(asked(read([...WAITING, result(4, "failed", "rejected")]))?.answer).toBe("rejected");
    expect(asked(read([...WAITING, result(4, "failed", "expired")]))?.answer).toBe("expired");
  });

  it("failed once approved, or was cancelled when it failed before any answer", () => {
    const approved = withApproval(read(WAITING), approval("approved"));
    expect(asked(read([result(4, "failed", "http_status")], approved))).toMatchObject({
      answer: "approved",
      ended: "failed",
    });
    const revoked = read([...WAITING, result(4, "failed", "credential_revoked")]);
    expect(asked(revoked)).toMatchObject({ answer: "expired", ended: "cancelled" });
    expect(asked(withApproval(revoked, approval("approved")))).toMatchObject({
      answer: "approved",
      ended: "failed",
    });
    expect(asked(withApproval(revoked, approval("cancelled")))).toMatchObject({
      answer: "expired",
      ended: "cancelled",
    });
  });

  it("stands as its route says after a reload, with the tree's version an answer names", () => {
    const newer = withApproval(read(WAITING), approval("pending", 2));
    const found = entriesOf(newer).find((entry) => entry.kind === "approval");
    expect(found?.kind === "approval" ? found.tree.version : 0).toBe(2);
    for (const [state, answer] of [
      ["approved", "approved"],
      ["rejected", "rejected"],
      ["expired", "expired"],
    ] as const) {
      expect(asked(withApproval(read(WAITING), approval(state)))?.answer).toBe(answer);
    }
    const ended = read([...WAITING, result(4, "failed", "rejected")]);
    expect(asked(withApproval(ended, approval("pending")))?.answer).toBe("rejected");
  });
});
