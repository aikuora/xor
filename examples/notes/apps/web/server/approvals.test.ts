// The approval routes of the app's server against a stand-in platform that keeps one approval as
// the platform API does: read with its tree as the person, answered once with an action node of
// that tree and its version, refused otherwise; only from the app's own pages, and never with a
// token or the platform's own words reaching the browser.
import { afterEach, describe, expect, it } from "vite-plus/test";

import { addNote } from "../src/approval/testing.ts";
import { PROJECT, cleanUp, signIn, standInPlatform, standInProvider, startApp } from "./testing.ts";
import type { PlatformStandIn, Running } from "./testing.ts";

afterEach(cleanUp);

const APPROVAL = "9d8e1b52-3f0a-4c6b-a1e7-7f2d5c3b9e10";
const OTHERS = "1a2b3c4d-5e6f-4a1b-8c2d-3e4f5a6b7c8d";
const ANSWERS = `/api/approvals/${APPROVAL}/answer`;

const TREE = addNote({ version: 2 });

/** The platform's one approval: pending, then answered once with an action node of version 2. */
function keepsAnApproval(platform: PlatformStandIn): void {
  let state = "pending";
  const at = `/v1/projects/${PROJECT}/approvals/${APPROVAL}`;
  platform.answering = (request, response, body) => {
    const send = (status: number, data: unknown) => {
      response.writeHead(status, { "content-type": "application/json" });
      response.end(JSON.stringify(data));
    };
    if (request.url === at) return send(200, { id: APPROVAL, state, tree: TREE });
    if (request.url !== `${at}/answer`) return send(404, { error: "no such approval" });
    const { node, tree_version } = JSON.parse(body) as { node: string; tree_version: number };
    if (
      state !== "pending" ||
      tree_version !== TREE.version ||
      !["approve", "reject"].includes(node)
    ) {
      return send(409, { error: "the approval was answered already" });
    }
    state = node === "approve" ? "approved" : "rejected";
    send(200, { id: APPROVAL, state, tree: TREE });
  };
}

async function setUp(): Promise<{ platform: PlatformStandIn; app: Running; cookie: string }> {
  const provider = await standInProvider();
  const platform = await standInPlatform();
  keepsAnApproval(platform);
  const app = await startApp(provider, platform);
  return { platform, app, cookie: await signIn(app, provider) };
}

/** An answer as the app's pages send it, with `body` as its JSON. */
function answering(app: Running, cookie: string, body: unknown, origin = app.address) {
  return app.browse(ANSWERS, {
    method: "POST",
    cookie,
    headers: { origin, "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

describe("an approval of the person's", () => {
  it("is read as the person, with the tree it is shown in", async () => {
    const { platform, app, cookie } = await setUp();
    const read = await app.browse(`/api/approvals/${APPROVAL}`, { cookie });
    expect(read.status).toBe(200);
    expect(JSON.parse(await app.read(read))).toEqual({
      id: APPROVAL,
      state: "pending",
      tree: TREE,
    });
    const [taken] = platform.takenAt(`/approvals/${APPROVAL}`);
    expect(taken?.authorization).toMatch(/^Bearer platform-token-\d+$/);
  });

  it("is answered once with an action node and its tree's version, then refused", async () => {
    const { platform, app, cookie } = await setUp();
    const approved = await answering(app, cookie, { node: "approve", tree_version: 2 });
    expect(approved.status).toBe(200);
    expect(JSON.parse(await app.read(approved))).toMatchObject({ state: "approved" });
    expect(platform.takenAt(`/approvals/${APPROVAL}/answer`)[0]?.body).toBe(
      '{"node":"approve","tree_version":2}',
    );
    const again = await answering(app, cookie, { node: "reject", tree_version: 2 });
    expect(again.status).toBe(409);
    expect(JSON.parse(await app.read(again))).toEqual({ error: "not_answerable" });
  });

  it("refuses another version, saying no more than the platform's refusal", async () => {
    const { app, cookie } = await setUp();
    const stale = await answering(app, cookie, { node: "approve", tree_version: 1 });
    expect(stale.status).toBe(409);
    expect(await app.read(stale)).toBe('{"error":"not_answerable"}');
  });

  it("is not found when the platform finds none of the person's", async () => {
    const { app, cookie } = await setUp();
    const none = await app.browse(`/api/approvals/${OTHERS}`, { cookie });
    expect(none.status).toBe(404);
    expect(JSON.parse(await app.read(none))).toEqual({ error: "not_found" });
  });
});

describe("what the approval routes refuse before asking the platform", () => {
  it("an answer with no node, a node too long, or a version that is not a count", async () => {
    const { platform, app, cookie } = await setUp();
    for (const body of [
      { tree_version: 2 },
      { node: "", tree_version: 2 },
      { node: "a".repeat(129), tree_version: 2 },
      { node: "approve", tree_version: 0 },
      { node: "approve", tree_version: 1.5 },
      { node: "approve", tree_version: 2 ** 32 },
      { node: "approve", tree_version: "2" },
      ["approve", 2],
    ]) {
      expect((await answering(app, cookie, body)).status).toBe(400);
    }
    expect(platform.takenAt(`/approvals/${APPROVAL}/answer`)).toEqual([]);
  });

  it("an answer from another site's page, a read named from one, or a path not an id", async () => {
    const { platform, app, cookie } = await setUp();
    const elsewhere = "https://elsewhere.example";
    expect(
      (await answering(app, cookie, { node: "approve", tree_version: 2 }, elsewhere)).status,
    ).toBe(403);
    const read = await app.browse(`/api/approvals/${APPROVAL}`, {
      cookie,
      headers: { origin: elsewhere },
    });
    expect(read.status).toBe(403);
    expect((await app.browse("/api/approvals/..%2Ftokens", { cookie })).status).toBe(404);
    expect((await app.browse(ANSWERS, { cookie })).status).toBe(404);
    expect(platform.takenAt(`/approvals/${APPROVAL}`)).toEqual([]);
    expect(platform.takenAt(`/approvals/${APPROVAL}/answer`)).toEqual([]);
  });

  it("anyone signed out, whose cookie names no session", async () => {
    const { app } = await setUp();
    const read = await app.browse(`/api/approvals/${APPROVAL}`);
    expect(read.status).toBe(401);
    expect(JSON.parse(await app.read(read))).toEqual({ error: "signed_out" });
  });

  it("and no answer carries a token or the app's secret", async () => {
    const { platform, app, cookie } = await setUp();
    await app.read(await app.browse(`/api/approvals/${APPROVAL}`, { cookie }));
    await app.read(await answering(app, cookie, { node: "approve", tree_version: 2 }));
    for (const token of platform.issued) {
      expect(app.answered.join("\n")).not.toContain(token);
    }
    expect(app.answered.join("\n")).not.toContain("Bearer");
  });
});
