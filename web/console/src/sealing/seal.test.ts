// The console seals as `vault` opens: the `info` is byte for byte the canonical form of the
// `protocol` crate's `sealed_info`, and what it seals opens with the project's private key and that
// `info` only, in the published format.
import { readFileSync } from "node:fs";

import { describe, expect, it } from "vite-plus/test";

import { fromBase64Url, toBase64Url } from "./base64url.ts";
import { sealedInfo } from "./info.ts";
import { SUITE, sealCredential } from "./seal.ts";

const PROJECT = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const OTHER_PROJECT = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
const TICKET = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b";
const OTHER_TICKET = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c00";
const KEY = "00000000-0000-4000-8000-000000000001";
const CREDENTIAL = "notes-test-credential"; // betterleaks:allow -- a made-up credential of a test

const text = (bytes: Uint8Array) => new TextDecoder().decode(bytes);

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
    expect(text(sealedInfo(PROJECT, "notes", TICKET))).toBe(
      `{"format":1,"name":"notes","project":"${PROJECT}","purpose":"connector","ticket":"${TICKET}"}`,
    );
  });

  it("escapes its strings as serde_json does", () => {
    const info = text(sealedInfo(PROJECT, 'https://idp.example/"a\\b"\u0001é', TICKET));
    expect(info).toContain(String.raw`"name":"https://idp.example/\"a\\b\"\u0001é"`);
  });
});

describe("sealing a credential", () => {
  it("opens with the project's key and its own info only", async () => {
    const { pair, publicKey } = await keyPair();
    const sealing = { project: PROJECT, connector: "notes", key: KEY, publicKey, ticket: TICKET };
    const sealed = await sealCredential(CREDENTIAL, sealing);
    expect([sealed.format, sealed.key, sealed.ticket]).toEqual([1, KEY, TICKET]);
    const info = sealedInfo(PROJECT, "notes", TICKET);
    expect(await opened(pair.privateKey, sealed, info)).toBe(CREDENTIAL);
    for (const other of [
      sealedInfo(OTHER_PROJECT, "notes", TICKET),
      sealedInfo(PROJECT, "files", TICKET),
      sealedInfo(PROJECT, "notes", OTHER_TICKET),
    ]) {
      expect(await opened(pair.privateKey, sealed, other)).toBeNull();
    }
    const stranger = await SUITE.GenerateKeyPair(true);
    expect(await opened(stranger.privateKey, sealed, info)).toBeNull();
  });

  it("is of the published format and holds nothing in clear", async () => {
    const { publicKey } = await keyPair();
    const sealing = { project: PROJECT, connector: "notes", key: KEY, publicKey, ticket: TICKET };
    const sealed = await sealCredential(CREDENTIAL, sealing);
    const path = new URL("../../../../contracts/external/sealed.schema.json", import.meta.url);
    const schema = JSON.parse(readFileSync(path, "utf8"));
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
      const sealing = { project: PROJECT, connector: "notes", key: KEY, publicKey, ticket: TICKET };
      await expect(sealCredential(CREDENTIAL, sealing)).rejects.toThrow();
    }
  });
});
