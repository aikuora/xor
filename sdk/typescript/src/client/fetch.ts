// How the generated requests reach the platform: each path is resolved against the platform's
// address the client was made with and sent with `fetch`, so the client runs wherever `fetch`
// runs: a browser, Node, Deno or a worker.

import { UnexpectedAnswer } from "./errors.ts";

/** The most bytes of a JSON answer the client reads; the session routes answer far less. */
export const ANSWER_LIMIT_BYTES = 1024 * 1024;

/** A request's options: `fetch`'s, and the platform's address its path is below. */
export interface PlatformInit extends RequestInit {
  readonly platform?: string;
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

/** Sends a generated request and reads its JSON answer, as the generated types describe it. */
export async function platformFetch<T>(path: string, init: PlatformInit): Promise<T> {
  const { platform, ...request } = init;
  const answer = await fetch(target(path, platform), request);
  const data = parsed(await bounded(answer));
  return { data, status: answer.status, headers: answer.headers } as T;
}

/** Sends the generated stream's request and gives its raw answer, which it reads as it arrives. */
export async function platformStream<T>(path: string, init: PlatformInit): Promise<T> {
  const { platform, ...request } = init;
  return (await fetch(target(path, platform), request)) as T;
}
