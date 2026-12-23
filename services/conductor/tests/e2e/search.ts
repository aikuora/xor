// What the search after an end-to-end flow looks for, and where it looks: each secret the flow
// handled in every form an echo could carry it, the key conductor signs platform tokens with as
// its file holds it and as its 32 bytes, and the header every platform token that key signs begins
// with; every key the stack made, `conductor`'s request key, each service key, each project's own
// key and each server's TLS private key, as its file holds it and in hex, base64 and base64url,
// with the units that mount each file; every governance token, one-time code and PKCE verifier a
// governance client's sign-ins made; the engine's own key, which signs its client assertions at the
// team issuer, and the header every client assertion begins with; in every place the stack, the
// browsers and the model keep text, each named by where it is.
import { createHash, createHmac, createPrivateKey, createPublicKey } from "node:crypto";

import { expect } from "vite-plus/test";

import type { Stack } from "./stack.ts";

/** Where text was kept, each place by its name, with its texts. */
export type Places = ReadonlyMap<string, string[]>;

/** A secret, by its name, and its forms, each by its name. */
export interface Sought {
  name: string;
  forms: ReadonlyMap<string, string>;
}

/** A JSON Web Token, as Dex, the team issuer and the platform sign them. */
export const TOKEN = /eyJ[\w-]+\.eyJ[\w-]+\./;

/** An Ed25519 private key's PKCS#8 (RFC 8410): a fixed 16-byte prefix, then the key's 32 bytes. */
const PKCS8_PREFIX_BYTES = 16;
const ED25519_KEY_BYTES = 32;

/** Base64url with the padding base64 would have. */
function padded(url: string): string {
  return url.padEnd(Math.ceil(url.length / 4) * 4, "=");
}

/** `forms` with each form the same as one before it left out. */
function distinct(forms: [string, string][]): ReadonlyMap<string, string> {
  const kept = new Map<string, string>();
  for (const [name, form] of forms) {
    if (![...kept.values()].includes(form)) kept.set(name, form);
  }
  return kept;
}

/** The secret in each form attack 10 of `security/credentials.md` lists for an echo, by name: raw,
 * base64 standard and URL-safe, each with and without padding, percent-encoded and form-encoded
 * (`application/x-www-form-urlencoded`, a space as `+`). */
export function formsOf(key: string): ReadonlyMap<string, string> {
  const base64 = Buffer.from(key).toString("base64");
  const url = Buffer.from(key).toString("base64url");
  return distinct([
    ["raw", key],
    ["base64", base64],
    ["unpadded base64", base64.replace(/=+$/, "")],
    ["URL-safe base64", padded(url)],
    ["unpadded URL-safe base64", url],
    ["percent-encoded", encodeURIComponent(key)],
    ["form-encoded", new URLSearchParams({ key }).toString().slice("key=".length)],
  ]);
}

/** The keys conductor's key file holds, one per line, each PKCS#8 in base64. */
function keyLines(file: string): string[] {
  return file
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
}

/** Each key of conductor's key file as the file holds it, and its 32 bytes in hex, base64 and
 * base64url, each with and without padding. */
export function signingKeyForms(file: string): ReadonlyMap<string, string> {
  return distinct(
    keyLines(file).flatMap((line, index) => {
      const key = Buffer.from(line, "base64").subarray(PKCS8_PREFIX_BYTES);
      expect(key).toHaveLength(ED25519_KEY_BYTES);
      const base64 = key.toString("base64");
      const url = key.toString("base64url");
      const forms: [string, string][] = [
        ["as its file holds it", line],
        ["in hex", key.toString("hex")],
        ["in base64", base64],
        ["in unpadded base64", base64.replace(/=+$/, "")],
        ["in base64url", url],
        ["in padded base64url", padded(url)],
      ];
      return forms.map(([name, form]): [string, string] => [`key ${index + 1} ${name}`, form]);
    }),
  );
}

/** The RFC 7638 thumbprint of the public half of the key that signs, the file's first. */
export function signingKeyId(file: string): string {
  const [first = ""] = keyLines(file);
  const key = createPrivateKey({ key: Buffer.from(first, "base64"), format: "der", type: "pkcs8" });
  const { crv, kty, x } = createPublicKey(key).export({ format: "jwk" });
  return createHash("sha256").update(JSON.stringify({ crv, kty, x })).digest("base64url");
}

/** The names of the forms of `forms` any of `texts` holds. */
export function echoed(forms: ReadonlyMap<string, string>, ...texts: string[]): string[] {
  return [...forms]
    .filter(([, form]) => texts.some((text) => text.includes(form)))
    .map(([name]) => name);
}

/** Where each form of each secret is found among `places`, as `<secret> <form> in <place>`. */
export function found(places: Places, sought: Sought[]): string[] {
  return sought.flatMap(({ name, forms }) =>
    [...places].flatMap(([where, texts]) =>
      echoed(forms, ...texts).map((form) => `${name} ${form} in ${where}`),
    ),
  );
}

/** The names of the containers whose configuration mounts a file named `file`. */
export function mounting(configurations: ReadonlyMap<string, string>, file: string): string[] {
  return [...configurations]
    .filter(([, inspected]) => {
      const [container]: unknown[] = JSON.parse(inspected) as unknown[];
      const mounts: unknown =
        typeof container === "object" && container !== null
          ? Reflect.get(container, "Mounts")
          : undefined;
      return (
        Array.isArray(mounts) &&
        mounts.some((mount: unknown) => String(Reflect.get(Object(mount), "Source")).endsWith(file))
      );
    })
    .map(([name]) => name);
}

/** The service keys, one per pair of a calling and a called unit, by file, and the units that read
 * each: `conductor`'s and `egress`'s to `vault`, `egress`'s to the record, `conductor`'s to
 * `egress`'s outbound requests, and `sandbox`'s to the work API, the root of each project's key. */
const SERVICE_KEYS = new Map([
  ["conductor-key", ["conductor", "vault"]],
  ["egress-key", ["egress", "vault"]],
  ["record-key", ["conductor", "egress"]],
  ["outbound-key", ["conductor", "egress"]],
  ["sandbox-key", ["conductor", "sandbox"]],
]);
/** The servers whose TLS private key the stack made, each read by that server alone. */
const SERVERS = ["conductor", "egress", "vault", "postgres", "openbao"];

/** `bytes` in hex, base64 and base64url, each with and without padding, by name. */
function bytesForms(bytes: Buffer): [string, string][] {
  const base64 = bytes.toString("base64");
  const url = bytes.toString("base64url");
  return [
    ["in hex", bytes.toString("hex")],
    ["in base64", base64],
    ["in unpadded base64", base64.replace(/=+$/, "")],
    ["in base64url", url],
    ["in padded base64url", padded(url)],
  ];
}

/** A key the units use as its text, as its file holds it in every form an echo could carry it,
 * and, when that text is hex, as its bytes. */
export function textKeyForms(text: string): ReadonlyMap<string, string> {
  const key = text.trim();
  const bytes = /^([0-9a-f]{2})+$/.test(key) ? bytesForms(Buffer.from(key, "hex")) : [];
  return distinct([...formsOf(key), ...bytes]);
}

/** A project's own key, the HMAC-SHA256 of its id under `sandbox`'s key, as `conductor` takes it,
 * in base64url, in every form an echo could carry it, and as its bytes. */
export function projectKeyForms(sandboxKey: string, project: string): ReadonlyMap<string, string> {
  const bytes = createHmac("sha256", sandboxKey.trim()).update(project).digest();
  return distinct([...formsOf(bytes.toString("base64url")), ...bytesForms(bytes)]);
}

/** A TLS private key's file, PKCS#8 in PEM: each line of its body as the file holds it, the whole
 * key in hex, base64 and base64url, and its private scalar the same ways. */
export function privateKeyForms(pem: string): ReadonlyMap<string, string> {
  const lines = pem.split("\n").filter((line) => line !== "" && !line.startsWith("-----"));
  const key = createPrivateKey(pem);
  const der = key.export({ format: "der", type: "pkcs8" });
  const scalar = Buffer.from(String(key.export({ format: "jwk" }).d), "base64url");
  return distinct([
    ...lines.map((line, index): [string, string] => [`line ${index + 1} of its file`, line]),
    ...bytesForms(der),
    ...bytesForms(scalar).map(([name, form]): [string, string] => [`its scalar ${name}`, form]),
  ]);
}

/** The names of the containers whose configuration mounts `file`, each by its unit. */
function mountingUnits(stack: Stack, configurations: ReadonlyMap<string, string>, file: string) {
  return mounting(configurations, `/${file}`)
    .map((name) => name.slice(`${stack.name}-`.length, -"-1".length))
    .sort();
}

/** Credentials attacks 11 and 15 for every key the stack made, each sought in every place: the
 * request key, each service key, each of `projects`' own keys and each server's TLS private key,
 * once each file is found mounted only in the units that read it. */
export async function stackKeys(
  stack: Stack,
  configurations: ReadonlyMap<string, string>,
  projects: string[],
): Promise<Sought[]> {
  const sought: Sought[] = [];
  const request = await stack.secret("keys/request-keys");
  expect(mountingUnits(stack, configurations, "request-keys")).toEqual(["conductor"]);
  sought.push({ name: "conductor's request key", forms: signingKeyForms(request) });
  for (const [file, units] of SERVICE_KEYS) {
    expect(mountingUnits(stack, configurations, file), file).toEqual(units);
    sought.push({ name: `the service key ${file}`, forms: textKeyForms(await stack.secret(file)) });
  }
  const sandboxKey = await stack.secret("sandbox-key");
  for (const project of projects) {
    sought.push({ name: `${project}'s key`, forms: projectKeyForms(sandboxKey, project) });
  }
  for (const server of SERVERS) {
    const file = `${server}.key`;
    expect(mountingUnits(stack, configurations, file), file).toEqual([server]);
    const forms = privateKeyForms(await stack.secret(`keys/${file}`));
    sought.push({ name: `${server}'s TLS private key`, forms });
  }
  return sought;
}

/** What a governance client's sign-ins made, each in every form an echo could carry it. */
export interface Signed {
  readonly tokens: string[];
  readonly codes: string[];
  readonly verifiers: string[];
}

/** Every governance token, one-time code, the providers' among them, and PKCE verifier `made`
 * holds, each by its kind and its place among them. */
export function governanceSought(made: Signed): Sought[] {
  const each = (kind: string, texts: string[]): Sought[] =>
    texts.map((text, index) => ({ name: `${kind} ${index + 1}`, forms: formsOf(text) }));
  return [
    ...each("governance token", made.tokens),
    ...each("one-time code", made.codes),
    ...each("PKCE verifier", made.verifiers),
  ];
}

/** The header every client assertion the engine signs at the team issuer begins with, in
 * base64url, as its signer writes it: the type JWT, EdDSA and the engine key's RFC 7638
 * thumbprint. */
export function assertionHeader(kid: string): string {
  return Buffer.from(JSON.stringify({ typ: "JWT", alg: "EdDSA", kid })).toString("base64url");
}

/** The engine's own key, as its file holds it and as its 32 bytes, once that file is found
 * mounted only in `conductor` and its thumbprint is `kid`, the one the operation API answers; and
 * the header of every client assertion it signs. */
export async function engineKeySought(
  stack: Stack,
  configurations: ReadonlyMap<string, string>,
  kid: string,
): Promise<Sought[]> {
  const file = await stack.secret("keys/engine-key");
  expect(mountingUnits(stack, configurations, "engine-key")).toEqual(["conductor"]);
  expect(signingKeyId(file)).toBe(kid);
  const header = new Map([["in base64url", assertionHeader(kid)]]);
  return [
    { name: "the engine's own key", forms: signingKeyForms(file) },
    { name: "the client assertions' header", forms: header },
  ];
}
