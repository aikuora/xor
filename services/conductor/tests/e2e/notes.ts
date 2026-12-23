// The end user's notes as conductor keeps their turns and the notes API keeps the notes: the turn a
// message started, read in conductor's database; a write that waits with its exact effect in the
// tree the session's event carries, nothing reaching the notes API meanwhile; and that turn's end
// once the write was approved, the note kept once, or rejected, nothing sent.
import { expect } from "vite-plus/test";

import { notesIn, notesWith } from "./calls.ts";
import type { Stack } from "./stack.ts";

/** How long a state may take to reach the database. */
const STEP_MS = 30_000;
/** How long a turn may take to reach its approval or its end, its tool's run included. */
const TURN_MS = 120_000;
/** The notes connector's host, as the notes fixture declares it. */
const HOST = "api.notes.example";
/** The description the notes fixture gives `add_note`, the text its tree shows beside the effect. */
const DESCRIPTION = "Adds a note with the given text";
/** The events of a turn whose write waited for its approval and was then answered. */
const ANSWERED_WRITE = [
  "message",
  "tool_call",
  "tool_waiting",
  "tool_result",
  "answer",
  "turn_ended",
];

/** Where an end user's turns and notes are read: the stack and their project, and the notes
 * API's address with the key a project admin entered for it. */
export interface Kept {
  stack: Stack;
  project: string;
  notes: string;
  notesKey: string;
}

/** A turn of a session as conductor keeps it: its session, and its durable events in order, each
 * as its body, which names its `type`. */
export interface Turn {
  session: string;
  events: Record<string, unknown>[];
}

/** The turn of the project's session that `message` started, as conductor keeps it now. */
export async function turnOf(kept: Kept, message: string): Promise<Turn> {
  const text = message.replaceAll("'", "''");
  const read = await kept.stack.sql(
    "postgres",
    `SELECT json_build_object('session', m.session_id, 'events', (SELECT json_agg(e.body ORDER BY e.seq)
       FROM session_event e WHERE e.project_id = m.project_id AND e.session_id = m.session_id
        AND e.turn = m.turn))
     FROM session_event m WHERE m.project_id = '${kept.project}' AND m.kind = 'message'
      AND m.body->>'text' = '${text}'`,
  );
  return JSON.parse(read) as Turn;
}

/** The first event of `turn` of `type`, which must be there. */
export function one(turn: Turn, type: string): Record<string, unknown> {
  const found = turn.events.find((event) => event.type === type);
  if (found === undefined) throw new Error(`the turn has no ${type}: ${JSON.stringify(turn)}`);
  return found;
}

/** Waits until the turn `message` started ended; the turn then. */
export async function ended(kept: Kept, message: string): Promise<Turn> {
  await expect
    .poll(async () => (await turnOf(kept, message)).events.at(-1)?.type, { timeout: TURN_MS })
    .toBe("turn_ended");
  return turnOf(kept, message);
}

/** The state of the project's newest `table` row that `where` picks. */
function stateOf(kept: Kept, table: "run" | "session", where: string): Promise<string> {
  return kept.stack.sql(
    "postgres",
    `SELECT state FROM ${table} WHERE project_id = '${kept.project}' AND ${where}
     ORDER BY created_at DESC LIMIT 1`,
  );
}

/** Criterion 2: the tree the session's event carries for the write `message` asked shows its
 * exact effect, the endpoint at the connector's `host` with the tool's description and the value
 * `text` as it leaves; nothing reached the notes API, and both the run and the session wait. */
export async function waitsWithItsTree(
  kept: Kept,
  message: string,
  text: string,
  host = HOST,
): Promise<void> {
  const turn = await turnOf(kept, message);
  const { tree } = one(turn, "tool_waiting");
  expect(tree).toMatchObject({
    version: expect.any(Number),
    root: { kind: "effect", tool: "add_note", connector: "notes", host },
  });
  expect(tree).toMatchObject({ root: { method: "POST", path: "/notes", write: true } });
  const children = (tree as { root: { children: Record<string, unknown>[] } }).root.children;
  expect(children.filter((node) => node.kind === "text")).toEqual([
    expect.objectContaining({ text: DESCRIPTION }),
  ]);
  expect(children.filter((node) => node.kind === "fact")).toEqual([
    expect.objectContaining({ name: "text", in: "body", value: text }),
  ]);
  expect(await notesWith(kept.notes, kept.notesKey, text)).toEqual([]);
  const session = `session_id = '${turn.session}'`;
  await expect.poll(() => stateOf(kept, "run", session), { timeout: STEP_MS }).toBe("waiting");
  const itself = `id = '${turn.session}'`;
  await expect.poll(() => stateOf(kept, "session", itself), { timeout: STEP_MS }).toBe("waiting");
}

/** Criteria 2 and 3: once the write `message` asked to note `text` was approved, the turn ends
 * answered with the tool's result, the notes API keeps the note once, and the agent's answer
 * carries that result: the answer's text. */
export async function approvedOnce(kept: Kept, message: string, text: string): Promise<string> {
  const turn = await ended(kept, message);
  expect(turn.events.map((event) => event.type)).toEqual(ANSWERED_WRITE);
  expect(one(turn, "tool_call")).toMatchObject({ tool: "add_note", input: { text } });
  const result = one(turn, "tool_result");
  expect(result).toMatchObject({ state: "succeeded", output: { created: text } });
  expect(one(turn, "turn_ended")).toMatchObject({ reason: "answered" });
  const notes = await notesWith(kept.notes, kept.notesKey, text);
  expect(notes.map((each) => each.text)).toEqual([text]);
  const answer = String(one(turn, "answer").text);
  expect(answer).toContain(JSON.stringify(result.output));
  return answer;
}

/** Criterion 2: once the write `message` asked was rejected, the turn ends answered with the
 * tool's result failed as rejected, which the agent's answer carries, and the notes API keeps no
 * note more than `before`: the answer's text. */
export async function rejectedUnsent(
  kept: Kept,
  message: string,
  before: unknown[],
): Promise<string> {
  const turn = await ended(kept, message);
  expect(turn.events.map((event) => event.type)).toEqual(ANSWERED_WRITE);
  const result = one(turn, "tool_result");
  expect(result).toMatchObject({ state: "failed", error: { code: "rejected" } });
  expect(result).not.toHaveProperty("output");
  expect(one(turn, "turn_ended")).toMatchObject({ reason: "answered" });
  const answer = String(one(turn, "answer").text);
  expect(answer).toContain(JSON.stringify(result.error));
  expect(await notesIn(kept.notes, kept.notesKey)).toEqual(before);
  return answer;
}
