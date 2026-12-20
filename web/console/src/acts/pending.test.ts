// An act asked for in this tab survives the way to the provider and back in `sessionStorage`,
// holding only what the platform hands out to seal with, and nothing when the platform refuses.

import { afterEach, describe, expect, it, vi } from "vite-plus/test";

import { askAndSignIn } from "./ask.ts";
import { forgetAct, keepAct, parsePending, pendingAct } from "./pending.ts";

const PROJECT = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const ACT = "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40";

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
    keepAct(storage, PROJECT, { kind: "revoke_credential", id: ACT, connector: "notes" });
    expect(pendingAct(storage, PROJECT, ACT)).toEqual({
      kind: "revoke_credential",
      id: ACT,
      connector: "notes",
    });
    expect(pendingAct(storage, PROJECT, "another")).toBeNull();
    expect(pendingAct(storage, "another-project", ACT)).toBeNull();
    forgetAct(storage, PROJECT);
    expect(pendingAct(storage, PROJECT, ACT)).toBeNull();
  });

  it("is read back only when it is whole", () => {
    expect(
      parsePending({ kind: "enter_credential", id: ACT, connector: "notes", key: "k" }),
    ).toBeNull();
    expect(parsePending({ kind: "approve_changes", id: ACT })).toBeNull();
    expect(parsePending({ kind: "something_else", id: ACT })).toBeNull();
    const storage = new Memory();
    storage.setItem(`xor-console:act:${PROJECT}`, "not json");
    expect(pendingAct(storage, PROJECT, ACT)).toBeNull();
  });

  it("is kept with the key and ticket to seal for, then the browser leaves for the provider", async () => {
    const answer = {
      id: ACT,
      kind: "enter_credential",
      key: "00000000-0000-4000-8000-000000000001",
      public_key: "Hq0b6M6eN0UOm3S5Gm5xP3yE0y3Q4bFq9mZ8wK1c2Dk",
      ticket: "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b",
      authorization_url: "https://accounts.example/authorize?prompt=login",
    };
    const fetched = vi.fn(async () => new Response(JSON.stringify(answer), { status: 201 }));
    vi.stubGlobal("fetch", fetched);
    const storage = new Memory();
    const go = vi.fn();
    await askAndSignIn(PROJECT, { kind: "enter_credential", connector: "notes" }, 1, {
      storage,
      go,
    });
    expect(go).toHaveBeenCalledWith(answer.authorization_url);
    expect(pendingAct(storage, PROJECT, ACT)).toEqual({
      kind: "enter_credential",
      id: ACT,
      connector: "notes",
      key: answer.key,
      publicKey: answer.public_key,
      ticket: answer.ticket,
    });
    expect(fetched).toHaveBeenCalledWith(
      `/v1/projects/${PROJECT}/acts`,
      expect.objectContaining({ method: "POST" }),
    );
  });

  it("is not kept when the platform refuses it", async () => {
    vi.stubGlobal(
      "fetch",
      async () => new Response(JSON.stringify({ error: "no session" }), { status: 401 }),
    );
    const storage = new Memory();
    const go = vi.fn();
    const asked = askAndSignIn(PROJECT, { kind: "revoke_credential", connector: "notes" }, 1, {
      storage,
      go,
    });
    await expect(asked).rejects.toThrow("no session");
    expect(go).not.toHaveBeenCalled();
    expect(storage.length).toBe(0);
  });
});
