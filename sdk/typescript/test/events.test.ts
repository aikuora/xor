// The session client's durable events: each kind the platform API names given whole, and one of a
// kind it does not know, or missing a field its kind requires, left out.

import { afterEach, describe, expect, test } from "vite-plus/test";

import { UnexpectedAnswer } from "../src/client/index.ts";
import type { SessionEventKind, Streamed } from "../src/client/index.ts";
import type { InterfaceTree } from "../src/generated/platform.ts";
import {
  SESSION,
  closePlatforms,
  connect,
  first,
  kept,
  platform,
  shown,
  streaming,
} from "./platform.ts";

afterEach(closePlatforms);

/** The tree an approval is shown in, with a node of each kind, one fact holding markup. */
const TREE = {
  id: "8a1d4c7e-5b2f-4e39-9c06-1f7e3a2b6d45",
  version: 2,
  root: {
    kind: "effect",
    id: "effect",
    tool: "rename_note",
    connector: "notes",
    host: "notes.example.com",
    method: "PATCH",
    path: "/notes/n1",
    write: true,
    children: [
      {
        kind: "fact",
        id: "fact-title",
        name: "title",
        in: "body",
        value: { said: ["<b>hello</b>", 1e300] },
      },
      { kind: "text", id: "description", text: "Renames a note." },
      { kind: "action", id: "reject", action: "reject" },
      { kind: "action", id: "approve", action: "approve" },
    ],
  },
} satisfies InterfaceTree;

/** One event of each kind the platform API names, with every field it may carry. */
const KINDS = {
  message: { type: "message", id: SESSION, text: "Add a note that says hello." },
  answer: { type: "answer", text: "I added it.", finish: "stop" },
  attempt_dropped: { type: "attempt_dropped", session_step: "t1/a1/1" },
  tool_call: {
    type: "tool_call",
    tool_call_id: "t1/a1/c1",
    tool: "add_note",
    input: { text: "hello" },
  },
  tool_waiting: {
    type: "tool_waiting",
    tool_call_id: "t1/a1/c1",
    approval_id: "9d8e1b52-3f0a-4c6b-a1e7-7f2d5c3b9e10",
    tree: TREE,
  },
  tool_result: {
    type: "tool_result",
    tool_call_id: "t1/a1/c1",
    state: "failed",
    error: { code: "no_grant", parameters: { tool: "add_note" } },
  },
  turn_ended: { type: "turn_ended", reason: "provider_failed", code: "rate_limited" },
} satisfies { [K in SessionEventKind["type"]]: Extract<SessionEventKind, { type: K }> };

/** A field each kind requires, beside its type. */
const REQUIRED: { [K in keyof typeof KINDS]: keyof (typeof KINDS)[K] } = {
  message: "id",
  answer: "text",
  attempt_dropped: "session_step",
  tool_call: "input",
  tool_waiting: "approval_id",
  tool_result: "state",
  turn_ended: "reason",
};

/** `event` without its field `name`. */
function without(event: object, name: string): Record<string, unknown> {
  return Object.fromEntries(Object.entries(event).filter(([field]) => field !== name));
}

/** What a stream serving `frames`, then a last `turn_ended` event of `seq` 99, gives before it. */
async function streamOf(frames: string[]): Promise<Streamed[]> {
  const address = await platform((_, response) => {
    streaming(response);
    for (const each of frames) {
      response.write(each);
    }
    response.write(kept(99, { type: "turn_ended", reason: "answered" }));
  });
  const given: Streamed[] = [];
  for await (const each of connect(address).stream(SESSION)) {
    if (each.type === "event" && each.event.seq === 99) {
      return given;
    }
    given.push(each);
  }
  return given;
}

describe("the stream's durable events", () => {
  test("gives an event of each kind whole, with its sequence, turn and time", async () => {
    const events = Object.values(KINDS);
    const given = await streamOf(events.map((event, index) => kept(index + 1, event)));
    expect(given).toEqual(
      events.map((event, index) => ({
        type: "event",
        event: { seq: index + 1, turn: 1, at: "2026-12-21T10:00:00Z", event },
      })),
    );
  });

  test("gives the optional fields only when the event has them", async () => {
    const given = await streamOf([
      kept(1, { type: "tool_result", tool_call_id: "t1/a1/c1", state: "succeeded", output: null }),
      kept(2, { type: "tool_result", tool_call_id: "t1/a1/c2", state: "failed", error: null }),
      kept(3, { type: "turn_ended", reason: "answered", code: null }),
    ]);
    expect(given.map((each) => each.type === "event" && each.event.event)).toStrictEqual([
      { type: "tool_result", tool_call_id: "t1/a1/c1", state: "succeeded", output: null },
      { type: "tool_result", tool_call_id: "t1/a1/c2", state: "failed", error: null },
      { type: "turn_ended", reason: "answered", code: null },
    ]);
  });

  test("leaves out an event of a kind it does not know", async () => {
    const given = await streamOf([
      kept(1, { type: "thinking", text: "Hm." }),
      kept(2, { text: "no type" }),
      kept(3, KINDS.answer),
    ]);
    expect(shown(given)).toEqual(["3 answer"]);
  });

  test.each(
    Object.values(KINDS).map((event) => [event.type, REQUIRED[event.type], event] as const),
  )("leaves out an event of kind %s without its %s", async (kind, field, event) => {
    const given = await streamOf([kept(1, without(event, field)), kept(2, event)]);
    expect(shown(given)).toEqual([`2 ${kind}`]);
  });

  test("leaves out an event whose fields are of another type or value", async () => {
    const given = await streamOf([
      kept(1, { ...KINDS.answer, text: 42 }),
      kept(2, { ...KINDS.tool_result, state: "done" }),
      kept(3, { ...KINDS.tool_result, error: { code: "no_grant" } }),
      kept(4, { ...KINDS.turn_ended, reason: "bored" }),
      kept(5, { ...KINDS.turn_ended, code: 7 }),
      kept(6, KINDS.message),
    ]);
    expect(shown(given)).toEqual(["6 message"]);
  });

  test("leaves out a tool_waiting whose tree lacks a field or holds a node of a kind it does not know", async () => {
    const child = (node: Record<string, unknown>) => ({
      ...KINDS.tool_waiting,
      tree: { ...TREE, root: { ...TREE.root, children: [node] } },
    });
    const given = await streamOf([
      kept(1, { ...KINDS.tool_waiting, tree: { ...TREE, version: 0 } }),
      kept(2, { ...KINDS.tool_waiting, tree: without(TREE, "root") }),
      kept(3, child({ kind: "markup", id: "html", html: "<script>alert(1)</script>" })),
      kept(4, child({ kind: "fact", id: "fact-text", name: "text", in: "header", value: "x" })),
      kept(5, child({ kind: "fact", id: "fact-text", name: "text", in: "body" })),
      kept(6, child({ kind: "action", id: "approve", action: "pay" })),
      kept(7, child({ kind: "text", id: "description" })),
      kept(8, KINDS.tool_waiting),
    ]);
    expect(shown(given)).toEqual(["8 tool_waiting"]);
  });

  test("leaves out a frame without its turn or its time, or with a sequence below 1", async () => {
    const frame = (fields: Record<string, unknown>) => `data: ${JSON.stringify(fields)}\n\n`;
    const given = await streamOf([
      frame({ seq: 1, at: "2026-12-21T10:00:00Z", event: KINDS.answer }),
      frame({ seq: 2, turn: 1, event: KINDS.answer }),
      frame({ seq: 0, turn: 1, at: "2026-12-21T10:00:00Z", event: KINDS.answer }),
      frame({ seq: 3, turn: 1, at: "2026-12-21T10:00:00Z", event: "answer" }),
      kept(4, KINDS.answer),
    ]);
    expect(shown(given)).toEqual(["4 answer"]);
  });

  test("a frame that is not a JSON object ends the stream with an UnexpectedAnswer", async () => {
    const address = await platform((_, response) => {
      streaming(response);
      response.write("data: [1]\n\n");
    });
    await expect(first(connect(address).stream(SESSION), 1)).rejects.toBeInstanceOf(
      UnexpectedAnswer,
    );
  });
});
