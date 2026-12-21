// The console seals as `vault` opens: the `info` is byte for byte the canonical form of the
// `protocol` crate's `sealed_info`, for a connector's credential and for a model provider's key,
// and what it seals opens with the project's private key and that `info` only, in the published
// format.
import { readFileSync } from "node:fs";

import { describe, expect, it } from "vite-plus/test";

import { fromBase64Url, toBase64Url } from "./base64url.ts";
import { sealedInfo } from "./info.ts";
import type { KeyTarget } from "./info.ts";
import { SUITE, sealCredential } from "./seal.ts";

const PROJECT = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const OTHER_PROJECT = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
const TICKET = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b";
const OTHER_TICKET = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c00";
const KEY = "00000000-0000-4000-8000-000000000001";
const CREDENTIAL = "notes-test-credential"; // betterleaks:allow -- a made-up credential of a test
const MODEL_KEY = "anthropic-test-model-key"; // betterleaks:allow -- a made-up model key of a test

const connector = (name: string): KeyTarget => ({ purpose: "connector", name });
const model = (name: string, kind: "anthropic" | "openai" = "anthropic"): KeyTarget => ({
  purpose: "model",
  name,
  kind,
});

const text = (bytes: Uint8Array) => new TextDecoder().decode(bytes);

function sealedSchema() {
  const path = new URL("../../../../contracts/external/sealed.schema.json", import.meta.url);
  return JSON.parse(readFileSync(path, "utf8"));
}

async function keyPair() {
  const pair = await SUITE.GenerateKeyPair(true);
  const publicKey = toBase64Url(await SUITE.SerializePublicKey(pair.publicKey));
  return { pair, publicKey };
}

async function opened(
  privateKey: CryptoKey,
  sealed: { enc: string; ciphertext: string },
  info: Uint8Array,
): Promise<string | null> {
  try {
    const enc = fromBase64Url(sealed.enc);
    const ciphertext = fromBase64Url(sealed.ciphertext);
    return text(await SUITE.Open(privateKey, enc, ciphertext, { info }));
  } catch {
    return null;
  }
}

describe("the sealed info", () => {
  it("is the canonical JSON protocol writes, in key order", () => {
    expect(text(sealedInfo(PROJECT, connector("notes"), TICKET))).toBe(
      `{"format":1,"name":"notes","project":"${PROJECT}","purpose":"connector","ticket":"${TICKET}"}`,
    );
  });

  it("escapes its strings as serde_json does", () => {
    const name = 'https://idp.example/"a\\b"\u0001é';
    const info = text(sealedInfo(PROJECT, connector(name), TICKET));
    expect(info).toContain(String.raw`"name":"https://idp.example/\"a\\b\"\u0001é"`);
  });

  it("names a model key's kind after its format, in key order, as protocol writes it", () => {
    expect(text(sealedInfo(PROJECT, model("anthropic"), TICKET))).toBe(
      `{"format":1,"kind":"anthropic","name":"anthropic","project":"${PROJECT}","purpose":"model","ticket":"${TICKET}"}`,
    );
    expect(text(sealedInfo(PROJECT, model("billing", "openai"), TICKET))).toBe(
      `{"format":1,"kind":"openai","name":"billing","project":"${PROJECT}","purpose":"model","ticket":"${TICKET}"}`,
    );
  });

  it("names no kind for a connector, even one named like a model provider", () => {
    const info = text(sealedInfo(PROJECT, connector("anthropic"), TICKET));
    expect(info).toBe(
      `{"format":1,"name":"anthropic","project":"${PROJECT}","purpose":"connector","ticket":"${TICKET}"}`,
    );
  });
});

describe("sealing a credential", () => {
  it("opens with the project's key and its own info only", async () => {
    const { pair, publicKey } = await keyPair();
    const target = connector("notes");
    const sealing = { project: PROJECT, target, key: KEY, publicKey, ticket: TICKET };
    const sealed = await sealCredential(CREDENTIAL, sealing);
    expect(sealed).toEqual({
      format: 1,
      key: KEY,
      ticket: TICKET,
      enc: sealed.enc,
      ciphertext: sealed.ciphertext,
    });
    const info = sealedInfo(PROJECT, target, TICKET);
    expect(await opened(pair.privateKey, sealed, info)).toBe(CREDENTIAL);
    for (const other of [
      sealedInfo(OTHER_PROJECT, target, TICKET),
      sealedInfo(PROJECT, connector("files"), TICKET),
      sealedInfo(PROJECT, target, OTHER_TICKET),
      sealedInfo(PROJECT, model("notes"), TICKET),
    ]) {
      expect(await opened(pair.privateKey, sealed, other)).toBeNull();
    }
    const stranger = await SUITE.GenerateKeyPair(true);
    expect(await opened(stranger.privateKey, sealed, info)).toBeNull();
  });

  it("is of the published format and holds nothing in clear", async () => {
    const { publicKey } = await keyPair();
    const sealing = {
      project: PROJECT,
      target: connector("notes"),
      key: KEY,
      publicKey,
      ticket: TICKET,
    };
    const sealed = await sealCredential(CREDENTIAL, sealing);
    const schema = sealedSchema();
    expect(Object.keys(sealed).sort()).toEqual([...schema.required].sort());
    const pattern = new RegExp(schema.properties.enc.pattern);
    expect(sealed.enc).toMatch(pattern);
    expect(sealed.enc).toHaveLength(schema.properties.enc.minLength);
    expect(sealed.ciphertext).toMatch(new RegExp(schema.properties.ciphertext.pattern));
    expect(sealed.ciphertext.length).toBeGreaterThanOrEqual(schema.properties.ciphertext.minLength);
    expect(JSON.stringify(sealed)).not.toContain(CREDENTIAL);
    expect(JSON.stringify(sealed)).not.toContain(toBase64Url(new TextEncoder().encode(CREDENTIAL)));
  });

  it("refuses a key that is not an X25519 key", async () => {
    for (const publicKey of ["", "AAAA"]) {
      const target = connector("notes");
      const sealing = { project: PROJECT, target, key: KEY, publicKey, ticket: TICKET };
      await expect(sealCredential(CREDENTIAL, sealing)).rejects.toThrow();
    }
  });
});

describe("sealing a model provider's key", () => {
  it("opens for its project, the purpose model, its provider's name and kind and its ticket only", async () => {
    const { pair, publicKey } = await keyPair();
    const target = model("anthropic");
    const sealing = { project: PROJECT, target, key: KEY, publicKey, ticket: TICKET };
    const sealed = await sealCredential(MODEL_KEY, sealing);
    expect(sealed.kind).toBe("anthropic");
    const info = sealedInfo(PROJECT, target, TICKET);
    expect(await opened(pair.privateKey, sealed, info)).toBe(MODEL_KEY);
    for (const other of [
      sealedInfo(OTHER_PROJECT, target, TICKET),
      sealedInfo(PROJECT, model("research"), TICKET),
      sealedInfo(PROJECT, model("anthropic", "openai"), TICKET),
      sealedInfo(PROJECT, connector("anthropic"), TICKET),
      sealedInfo(PROJECT, target, OTHER_TICKET),
    ]) {
      expect(await opened(pair.privateKey, sealed, other)).toBeNull();
    }
  });

  it("is of the published format, with its kind, and holds nothing in clear", async () => {
    const { publicKey } = await keyPair();
    const target = model("billing", "openai");
    const sealing = { project: PROJECT, target, key: KEY, publicKey, ticket: TICKET };
    const sealed = await sealCredential(MODEL_KEY, sealing);
    const schema = sealedSchema();
    expect(Object.keys(sealed).sort()).toEqual([...schema.required, "kind"].sort());
    expect(schema.$defs.ProviderKind.enum).toContain(sealed.kind);
    expect(sealed.kind).toBe("openai");
    expect(JSON.stringify(sealed)).not.toContain(MODEL_KEY);
    expect(JSON.stringify(sealed)).not.toContain(toBase64Url(new TextEncoder().encode(MODEL_KEY)));
  });
});
