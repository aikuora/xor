// An act asked for in this tab survives the way to the provider and back in `sessionStorage`,
// holding only what the platform hands out to seal with, and nothing when the platform refuses;
// entering and revoking a key, a connector's or a model provider's, and adding and removing an app,
// each ask the platform for the act and leave to sign in again before anything is performed.

import { afterEach, describe, expect, it, vi } from "vite-plus/test";

import type { KeyTarget } from "../sealing/info.ts";
import { appActRequest, askAndSignIn, keyActRequest } from "./ask.ts";
import { forgetAct, keepAct, parsePending, pendingAct } from "./pending.ts";

const PROJECT = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const ACT = "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40";
const NOTES: KeyTarget = { purpose: "connector", name: "notes" };
const ANTHROPIC: KeyTarget = { purpose: "model", name: "anthropic", kind: "anthropic" };
const ENTERING = {
  key: "00000000-0000-4000-8000-000000000001",
  public_key: "Hq0b6M6eN0UOm3S5Gm5xP3yE0y3Q4bFq9mZ8wK1c2Dk",
  ticket: "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b",
};
const SIGN_IN = "https://accounts.example/authorize?prompt=login";
const NOTES_WEB = { issuer: "https://accounts.example", clientId: "notes-web" };

/** The platform's answer to asking for an act of `kind`, with its sign-in. */
function asked(kind: "enter_credential" | "revoke_credential" | "add_app" | "remove_app") {
  const sealing =
    kind === "enter_credential" ? ENTERING : { key: null, public_key: null, ticket: null };
  return { id: ACT, kind, ...sealing, authorization_url: SIGN_IN };
}

/** Stands in for the platform, answering every request with `answer`, and records each request. */
function platform(answer: unknown) {
  const fetched = vi.fn(async (_url: string, _init: RequestInit) =>
    Response.json(answer, { status: 201 }),
  );
  vi.stubGlobal("fetch", fetched);
  return fetched;
}

/** The body of the `index`th request made, as JSON. */
function bodyOf(fetched: ReturnType<typeof platform>, index = 0): unknown {
  const body = fetched.mock.calls[index]?.[1].body;
  return typeof body === "string" ? JSON.parse(body) : null;
}

class Memory implements Storage {
  #items = new Map<string, string>();
  get length() {
    return this.#items.size;
  }
  clear() {
    this.#items.clear();
  }
  getItem(key: string) {
    return this.#items.get(key) ?? null;
  }
  key(index: number) {
    return [...this.#items.keys()][index] ?? null;
  }
  removeItem(key: string) {
    this.#items.delete(key);
  }
  setItem(key: string, value: string) {
    this.#items.set(key, value);
  }
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("a pending act", () => {
  it("comes back by its id, in its project only, until it is forgotten", () => {
    const storage = new Memory();
    keepAct(storage, PROJECT, { kind: "revoke_credential", id: ACT, target: NOTES });
    expect(pendingAct(storage, PROJECT, ACT)).toEqual({
      kind: "revoke_credential",
      id: ACT,
      target: NOTES,
    });
    expect(pendingAct(storage, PROJECT, "another")).toBeNull();
    expect(pendingAct(storage, "another-project", ACT)).toBeNull();
    forgetAct(storage, PROJECT);
    expect(pendingAct(storage, PROJECT, ACT)).toBeNull();
  });

  it("is read back only when it is whole", () => {
    expect(parsePending({ kind: "enter_credential", id: ACT, target: NOTES, key: "k" })).toBeNull();
    expect(parsePending({ kind: "approve_changes", id: ACT })).toBeNull();
    for (const target of [
      { purpose: "model", name: "anthropic" },
      { purpose: "model", name: "anthropic", kind: "azure" },
      { purpose: "connector" },
      { purpose: "oidc-client", name: "notes" },
      "notes",
    ]) {
      expect(parsePending({ kind: "revoke_credential", id: ACT, target })).toBeNull();
    }
    for (const app of [
      { issuer: NOTES_WEB.issuer },
      { clientId: "notes-web" },
      "notes-web",
      null,
    ]) {
      expect(parsePending({ kind: "add_app", id: ACT, app })).toBeNull();
    }
    expect(parsePending({ kind: "remove_app", id: ACT, target: NOTES })).toBeNull();
    expect(parsePending({ kind: "something_else", id: ACT })).toBeNull();
    const storage = new Memory();
    storage.setItem(`xor-console:act:${PROJECT}`, "not json");
    expect(pendingAct(storage, PROJECT, ACT)).toBeNull();
  });

  it("is kept with the key and ticket to seal for, then the browser leaves for the provider", async () => {
    const answer = asked("enter_credential");
    const fetched = platform(answer);
    const storage = new Memory();
    const go = vi.fn();
    await askAndSignIn(PROJECT, keyActRequest("enter_credential", NOTES), 1, { storage, go });
    expect(go).toHaveBeenCalledWith(answer.authorization_url);
    expect(pendingAct(storage, PROJECT, ACT)).toEqual({
      kind: "enter_credential",
      id: ACT,
      target: NOTES,
      key: answer.key,
      publicKey: answer.public_key,
      ticket: answer.ticket,
    });
    expect(fetched).toHaveBeenCalledWith(
      `/v1/projects/${PROJECT}/acts`,
      expect.objectContaining({ method: "POST" }),
    );
    expect(bodyOf(fetched)).toEqual({ kind: "enter_credential", connector: "notes" });
  });

  it("names a model provider's purpose, name and kind, and no connector", () => {
    expect(keyActRequest("enter_credential", ANTHROPIC)).toEqual({
      kind: "enter_credential",
      purpose: "model",
      provider: { name: "anthropic", kind: "anthropic" },
    });
    expect(keyActRequest("revoke_credential", ANTHROPIC)).toEqual({
      kind: "revoke_credential",
      purpose: "model",
      provider: { name: "anthropic", kind: "anthropic" },
    });
    expect(keyActRequest("revoke_credential", NOTES)).toEqual({
      kind: "revoke_credential",
      connector: "notes",
    });
  });

  it("entering or revoking a model key each sign in again before anything is performed", async () => {
    for (const kind of ["enter_credential", "revoke_credential"] as const) {
      const fetched = platform(asked(kind));
      const storage = new Memory();
      const go = vi.fn();
      await askAndSignIn(PROJECT, keyActRequest(kind, ANTHROPIC), 1, { storage, go });
      expect(fetched).toHaveBeenCalledTimes(1);
      expect(fetched.mock.calls[0]?.[0]).toBe(`/v1/projects/${PROJECT}/acts`);
      expect(bodyOf(fetched)).toEqual({
        kind,
        purpose: "model",
        provider: { name: "anthropic", kind: "anthropic" },
      });
      expect(go).toHaveBeenCalledWith(SIGN_IN);
      expect(pendingAct(storage, PROJECT, ACT)).toMatchObject({ kind, id: ACT, target: ANTHROPIC });
      vi.unstubAllGlobals();
    }
  });

  it("keeps two model providers of one kind apart, and apart from a connector of their name", async () => {
    const research: KeyTarget = { purpose: "model", name: "research", kind: "anthropic" };
    const notes: KeyTarget = { purpose: "model", name: "notes", kind: "openai" };
    for (const target of [ANTHROPIC, research, notes]) {
      platform(asked("revoke_credential"));
      const storage = new Memory();
      await askAndSignIn(PROJECT, keyActRequest("revoke_credential", target), 1, {
        storage,
        go: vi.fn(),
      });
      expect(pendingAct(storage, PROJECT, ACT)).toEqual({
        kind: "revoke_credential",
        id: ACT,
        target,
      });
    }
  });

  it("adding or removing an app each sign in again, kept with the app alone", async () => {
    for (const kind of ["add_app", "remove_app"] as const) {
      const fetched = platform(asked(kind));
      const storage = new Memory();
      const go = vi.fn();
      await askAndSignIn(PROJECT, appActRequest(kind, NOTES_WEB), 0, { storage, go });
      expect(fetched).toHaveBeenCalledTimes(1);
      expect(bodyOf(fetched)).toEqual({
        kind,
        app: { issuer: NOTES_WEB.issuer, client_id: "notes-web" },
      });
      expect(go).toHaveBeenCalledWith(SIGN_IN);
      expect(pendingAct(storage, PROJECT, ACT)).toEqual({ kind, id: ACT, app: NOTES_WEB });
      vi.unstubAllGlobals();
    }
  });

  it("is not kept when the platform refuses it", async () => {
    vi.stubGlobal(
      "fetch",
      async () => new Response(JSON.stringify({ error: "no session" }), { status: 401 }),
    );
    const storage = new Memory();
    const go = vi.fn();
    const asking = askAndSignIn(PROJECT, keyActRequest("revoke_credential", ANTHROPIC), 1, {
      storage,
      go,
    });
    await expect(asking).rejects.toThrow("no session");
    expect(go).not.toHaveBeenCalled();
    expect(storage.length).toBe(0);
  });
});
