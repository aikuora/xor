// How the generated requests reach the platform: each path is resolved against the platform's
// address the client was made with and sent with `fetch`, so the client runs wherever `fetch`
// runs: a browser, Node, Deno or a worker. A request made with a token source asks it for the
// current platform token just before it is sent, so a stream connecting again carries a fresh one;
// a source that fails ends the stream, which would otherwise connect again and ask it forever.

import { UnexpectedAnswer } from "./errors.ts";

/** The most bytes of a JSON answer the client reads; the session routes answer far less. */
export const ANSWER_LIMIT_BYTES = 1024 * 1024;

/** What answers the current platform token, asked for before each request that carries one. */
export type TokenSource = () => string | Promise<string>;

/**
 * A request's options: `fetch`'s, the platform's address its path is below, and the source of the
 * platform token it carries as `Authorization: Bearer`, if it carries one.
 */
export interface PlatformInit extends RequestInit {
  readonly platform?: string;
  readonly token?: TokenSource;
}

/** The URL of `path` on `platform`. */
function target(path: string, platform: string | undefined): URL {
  if (platform === undefined) {
    throw new TypeError("a request to the platform needs the platform's address");
  }
  return new URL(path, platform);
}

/** The answer's body as text, refusing one over `ANSWER_LIMIT_BYTES`. */
async function bounded(answer: Response): Promise<string> {
  if (answer.body === null) {
    return "";
  }
  const reader = answer.body.getReader();
  const decoder = new TextDecoder();
  let text = "";
  let bytes = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) {
      return text + decoder.decode();
    }
    bytes += value.byteLength;
    if (bytes > ANSWER_LIMIT_BYTES) {
      await reader.cancel();
      throw new UnexpectedAnswer(`the platform answered over ${ANSWER_LIMIT_BYTES} bytes`);
    }
    text += decoder.decode(value, { stream: true });
  }
}

/** The answer's JSON, or its text when it is not JSON, such as a proxy's page. */
function parsed(text: string): unknown {
  if (text === "") {
    return {};
  }
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return text;
  }
}

/**
 * `failure`, marked so the generated stream throws it rather than connect again: itself when it can
 * be marked, else an `Error` caused by it.
 */
function fatal(failure: unknown): unknown {
  const marked =
    typeof failure === "object" && failure !== null && Object.isExtensible(failure)
      ? failure
      : new Error("the platform token could not be had", { cause: failure });
  return Object.assign(marked, { orvalSseFatal: true });
}

/** The platform token `source` answers now; its failure is fatal to a stream. */
async function current(source: TokenSource): Promise<string> {
  try {
    return await source();
  } catch (failure) {
    throw fatal(failure);
  }
}

/**
 * The URL of `path` on the platform `init` names, and `fetch`'s own options, carrying the token
 * its source answers now when it has one.
 */
async function prepared(path: string, init: PlatformInit): Promise<[URL, RequestInit]> {
  const { platform, token, ...request } = init;
  const url = target(path, platform);
  if (token === undefined) {
    return [url, request];
  }
  const headers = new Headers(request.headers);
  headers.set("authorization", `Bearer ${await current(token)}`);
  return [url, { ...request, headers }];
}

/** Sends a generated request and reads its JSON answer, as the generated types describe it. */
export async function platformFetch<T>(path: string, init: PlatformInit): Promise<T> {
  const answer = await fetch(...(await prepared(path, init)));
  const data = parsed(await bounded(answer));
  return { data, status: answer.status, headers: answer.headers } as T;
}

/**
 * Sends the generated stream's request and gives its raw answer, which it reads as it arrives;
 * the stream calls it again, with the same options, each time it connects again.
 */
export async function platformStream<T>(path: string, init: PlatformInit): Promise<T> {
  return (await fetch(...(await prepared(path, init)))) as T;
}
