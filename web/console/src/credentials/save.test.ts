// A key typed into the page reaches the platform only sealed in this browser, for the project's
// key, its purpose and what it is for: the act's payload is the sealed object and nothing else, the
// field is cleared before the platform is asked, and only the project's private key with that very
// `info` opens it, never another provider's, even of the same kind, nor a connector's of its name.
import { afterEach, describe, expect, it, vi } from "vite-plus/test";

import type { KeyTarget } from "../sealing/info.ts";
import { fromBase64Url, toBase64Url } from "../sealing/base64url.ts";
import { sealedInfo } from "../sealing/info.ts";
import { SUITE } from "../sealing/seal.ts";
import { sealAndPerform } from "./save.ts";

const PROJECT = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const ACT = "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40";
const KEY = "00000000-0000-4000-8000-000000000001";
const TICKET = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b";
const MODEL_KEY = "anthropic-test-model-key-0123"; // betterleaks:allow -- a made-up model key of a test
const ANTHROPIC: KeyTarget = { purpose: "model", name: "anthropic", kind: "anthropic" };

afterEach(() => {
  vi.unstubAllGlobals();
});

/** Enters `typed` for `target` against a stand-in platform; answers what reached it, and when. */
async function entered(target: KeyTarget, typed: string) {
  const pair = await SUITE.GenerateKeyPair(true);
  const publicKey = toBase64Url(await SUITE.SerializePublicKey(pair.publicKey));
  const input = { value: typed };
  const seen: { url: string; body: string; field: string }[] = [];
  vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
    seen.push({ url, body: typeof init.body === "string" ? init.body : "", field: input.value });
    return Response.json({ id: ACT, kind: "enter_credential", state: "performed" });
  });
  const act = {
    kind: "enter_credential" as const,
    id: ACT,
    target,
    key: KEY,
    publicKey,
    ticket: TICKET,
  };
  await sealAndPerform(input, PROJECT, act);
  return { pair, input, seen };
}

/** `value` as a JSON object, or the test fails saying what it was. */
function fieldsOf(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`not a JSON object: ${JSON.stringify(value)}`);
  }
  return Object.fromEntries(Object.entries(value));
}

async function opens(privateKey: CryptoKey, sealed: Record<string, unknown>, target: KeyTarget) {
  const [enc, ciphertext] = [sealed.enc, sealed.ciphertext];
  if (typeof enc !== "string" || typeof ciphertext !== "string") return null;
  const info = sealedInfo(PROJECT, target, TICKET);
  try {
    const opened = await SUITE.Open(privateKey, fromBase64Url(enc), fromBase64Url(ciphertext), {
      info,
    });
    return new TextDecoder().decode(opened);
  } catch {
    return null;
  }
}

describe("entering a model provider's key", () => {
  it("sends the platform only the key sealed for the project, model and its provider", async () => {
    const { pair, input, seen } = await entered(ANTHROPIC, MODEL_KEY);
    expect(seen.map((each) => each.url)).toEqual([`/v1/projects/${PROJECT}/acts/${ACT}/perform`]);
    const [request] = seen;
    if (request === undefined) throw new Error("the act was performed");
    expect(request.field).toBe("");
    expect(input.value).toBe("");
    expect(request.body).not.toContain(MODEL_KEY);
    expect(request.body).not.toContain(toBase64Url(new TextEncoder().encode(MODEL_KEY)));
    expect(request.body).not.toContain(btoa(MODEL_KEY));
    const payload = fieldsOf(JSON.parse(request.body));
    expect(Object.keys(payload)).toEqual(["sealed"]);
    const sealed = fieldsOf(payload.sealed);
    expect(Object.keys(sealed).sort()).toEqual(
      ["ciphertext", "enc", "format", "key", "kind", "ticket"].sort(),
    );
    expect(sealed).toMatchObject({ format: 1, key: KEY, ticket: TICKET, kind: "anthropic" });
    expect(await opens(pair.privateKey, sealed, ANTHROPIC)).toBe(MODEL_KEY);
    for (const other of [
      { purpose: "model", name: "research", kind: "anthropic" },
      { purpose: "model", name: "anthropic", kind: "openai" },
      { purpose: "connector", name: "anthropic" },
    ] satisfies KeyTarget[]) {
      expect(await opens(pair.privateKey, sealed, other)).toBeNull();
    }
  });

  it("sends a connector's credential sealed with no kind, as before", async () => {
    const notes: KeyTarget = { purpose: "connector", name: "notes" };
    const { pair, seen } = await entered(notes, MODEL_KEY);
    const sealed = fieldsOf(fieldsOf(JSON.parse(seen[0]?.body ?? "{}")).sealed);
    expect(Object.keys(sealed)).not.toContain("kind");
    expect(await opens(pair.privateKey, sealed, notes)).toBe(MODEL_KEY);
  });
});
