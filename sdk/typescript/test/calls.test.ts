// The tool-call and approval routes against a stand-in platform that answers as the platform API
// does: what each asks for and carries, each answer rebuilt from the fields checked, a refused
// answer told apart from a turn under way, and an approval's tree drawn by `<Tree>` as it is read.

import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, test } from "vite-plus/test";

import {
  AnswerRefused,
  approvalFrom,
  eventFrom,
  PlatformError,
  TurnUnderWay,
  UnexpectedAnswer,
} from "../src/client/index.ts";
import { Tree } from "../src/react.ts";
import type { TreeComponents } from "../src/react.ts";
import { PROJECT, TOKEN, closePlatforms, connect, json, platform } from "./platform.ts";
import { addNote } from "./trees.ts";

const CALL = "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22";
const APPROVAL = "9d8e1b52-3f0a-4c6b-a1e7-7f2d5c3b9e10";
const CALLS = `/v1/projects/${PROJECT}/tool-calls`;
const APPROVALS = `/v1/projects/${PROJECT}/approvals`;

/** An approval of `add_note({text: "hello"})` as the platform answers it, with `extra` fields. */
function approval(state: string, extra: Record<string, unknown> = {}): Record<string, unknown> {
  const tree = addNote("hello", "Adds a note.");
  const [words, ...rest] = tree.root.children ?? [];
  return {
    id: APPROVAL,
    state,
    tree: { ...tree, root: { ...tree.root, children: [{ ...words, ...extra }, ...rest] } },
  };
}

/** A stand-in that records each request and answers `status` with `body`. */
async function answering(
  status: number,
  body: unknown,
): Promise<{ address: string; asked: string[] }> {
  const asked: string[] = [];
  const address = await platform((request, response, sent) => {
    asked.push(`${request.method} ${request.url} ${sent} ${request.headers.authorization}`);
    json(response, status, body);
  });
  return { address, asked };
}

afterEach(closePlatforms);

describe("toolCalls", () => {
  test("asks for a call of a tool with its input, queued at once", async () => {
    const { address, asked } = await answering(202, { id: CALL, state: "queued" });
    const accepted = await connect(address).toolCalls.request("add_note", { text: "hello" });
    expect(accepted).toEqual({ id: CALL, state: "queued" });
    expect(asked).toEqual([
      `POST ${CALLS} {"tool":"add_note","input":{"text":"hello"}} Bearer ${TOKEN}`,
    ]);
  });

  test("reads where a call stands, rejected or expired among its states", async () => {
    for (const state of ["waiting", "rejected", "expired"]) {
      const call = { id: CALL, tool: "add_note", state, output: null, approval_id: null };
      const { address, asked } = await answering(200, { ...call, extra: 1 });
      expect(await connect(address).toolCalls.read(CALL)).toEqual(call);
      expect(asked).toEqual([`GET ${CALLS}/${CALL}  Bearer ${TOKEN}`]);
    }
  });

  test("refuses an answer outside the contract, and a tool the project grants nothing for", async () => {
    const odd = await answering(200, { id: CALL, tool: "add_note", state: "lost", output: null });
    await expect(connect(odd.address).toolCalls.read(CALL)).rejects.toBeInstanceOf(
      UnexpectedAnswer,
    );
    const unqueued = await answering(202, { state: "queued" });
    const request = connect(unqueued.address).toolCalls.request("add_note", {});
    await expect(request).rejects.toBeInstanceOf(UnexpectedAnswer);
    const ungranted = await answering(404, { error: "no Grant for the tool" });
    const refused = connect(ungranted.address).toolCalls.request("add_note", {});
    await expect(refused).rejects.toMatchObject({ status: 404, message: "no Grant for the tool" });
  });

  test("refuses an id that is not a UUID before anything is sent", async () => {
    const { address, asked } = await answering(200, {});
    await expect(connect(address).toolCalls.read("../tokens")).rejects.toBeInstanceOf(TypeError);
    await expect(connect(address).approvals.read("../tokens")).rejects.toBeInstanceOf(TypeError);
    expect(asked).toEqual([]);
  });
});

describe("approvals", () => {
  test("reads an approval with its tree, rebuilt with only the fields the contract names", async () => {
    const { address, asked } = await answering(200, approval("pending", { onclick: "x" }));
    const read = await connect(address).approvals.read(APPROVAL);
    expect(read).toEqual(approval("pending"));
    expect(asked).toEqual([`GET ${APPROVALS}/${APPROVAL}  Bearer ${TOKEN}`]);
  });

  test("answers with an action node and the tree's version, as Tree's onAct gives them", async () => {
    const { address, asked } = await answering(200, approval("approved"));
    const answered = await connect(address).approvals.answer(APPROVAL, "approve", 2);
    expect(answered.state).toBe("approved");
    expect(asked).toEqual([
      `POST ${APPROVALS}/${APPROVAL}/answer {"node":"approve","tree_version":2} Bearer ${TOKEN}`,
    ]);
  });

  test("tells an answer the platform did not take apart from a turn under way", async () => {
    const { address } = await answering(409, { error: "the approval expired" });
    const answer = connect(address).approvals.answer(APPROVAL, "approve", 1);
    await expect(answer).rejects.toBeInstanceOf(AnswerRefused);
    await expect(answer).rejects.not.toBeInstanceOf(TurnUnderWay);
    await expect(answer).rejects.toMatchObject({ status: 409, message: "the approval expired" });
    const gone = await answering(404, { error: "no such approval" });
    const unknown = connect(gone.address).approvals.answer(APPROVAL, "approve", 1);
    await expect(unknown).rejects.toBeInstanceOf(PlatformError);
  });

  test("refuses an approval whose tree holds a node of an unknown kind or lacks its version", async () => {
    const strange = approval("pending");
    const tree = strange.tree as { version?: number; root: { children: unknown[] } };
    tree.root.children.push({ kind: "script", id: "x", text: "alert(1)" });
    const odd = await answering(200, strange);
    await expect(connect(odd.address).approvals.read(APPROVAL)).rejects.toBeInstanceOf(
      UnexpectedAnswer,
    );
    delete tree.version;
    tree.root.children.pop();
    const unversioned = await answering(200, strange);
    const read = connect(unversioned.address).approvals.read(APPROVAL);
    await expect(read).rejects.toBeInstanceOf(UnexpectedAnswer);
  });

  test("gives a tree Tree draws as it was read", async () => {
    const { address } = await answering(200, approval("pending"));
    const { tree } = await connect(address).approvals.read(APPROVAL);
    const components: TreeComponents = {
      effect: ({ node, children }) => createElement("section", { title: node.tool }, children),
      fact: ({ json }) => createElement("code", null, json),
      text: ({ node }) => createElement("p", null, node.text),
      action: ({ node }) => createElement("button", null, node.action),
    };
    const html = renderToStaticMarkup(
      createElement(Tree, { tree, components, onAct: () => undefined }),
    );
    expect(html).toBe(
      '<section title="add_note"><p>Adds a note.</p><code>&quot;hello&quot;</code><button>approve</button><button>reject</button></section>',
    );
  });
});

describe("readers for an app's pages", () => {
  test("read an approval and a durable event its server relays, as the client reads them", () => {
    expect(approvalFrom(approval("pending", { onclick: "x" }))).toEqual(approval("pending"));
    expect(approvalFrom({ ...approval("pending"), state: "lost" })).toBeUndefined();
    const { tree } = approval("pending");
    const waiting = { type: "tool_waiting", tool_call_id: "t1/a1/c1", approval_id: APPROVAL, tree };
    const event = { seq: 3, turn: 1, at: "2026-12-22T10:00:00Z", event: waiting };
    expect(eventFrom(event)).toEqual(event);
    expect(
      eventFrom({ ...event, event: { ...waiting, tree: { id: "x", root: {} } } }),
    ).toBeUndefined();
    expect(eventFrom("not an event")).toBeUndefined();
  });
});
