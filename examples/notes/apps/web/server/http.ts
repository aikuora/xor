// How the app's server answers a browser: the headers every answer carries, so its pages run only
// their own files and no other site frames them; JSON answers no cache keeps; and a request body
// read only up to a limit, and only from the app's own pages.
import type { IncomingMessage, ServerResponse } from "node:http";

/** The only sources the pages load from: no inline code, no other site, Trusted Types with none. */
export const POLICY =
  "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; " +
  "connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; " +
  "require-trusted-types-for 'script'; trusted-types 'none'";

/** The most bytes of a request body the server reads; a message to the assistant is far less. */
export const BODY_LIMIT_BYTES = 64 * 1024;

/** Every answer's headers: the policy, and no sniffing, referrer or opener across sites. */
export const SECURITY_HEADERS: Readonly<Record<string, string>> = {
  "content-security-policy": POLICY,
  "x-content-type-options": "nosniff",
  "referrer-policy": "no-referrer",
  "cross-origin-opener-policy": "same-origin",
  "x-frame-options": "DENY",
};

/** A request the server refuses with `status` and the code `error`, saying no more. */
export class Refused extends Error {
  readonly status: number;
  readonly error: string;

  constructor(status: number, error: string) {
    super(error);
    this.name = "Refused";
    this.status = status;
    this.error = error;
  }
}

/** Answers `body` as JSON with `status`, kept by no cache, with `headers` besides. */
export function answer(
  response: ServerResponse,
  status: number,
  body: unknown,
  headers: Readonly<Record<string, string | string[]>> = {},
): void {
  response.writeHead(status, {
    ...SECURITY_HEADERS,
    ...headers,
    "content-type": "application/json",
    "cache-control": "no-store",
  });
  response.end(JSON.stringify(body));
}

/** Sends the browser to `location`, setting `cookies`. */
export function redirect(response: ServerResponse, location: string, cookies: string[] = []): void {
  response.writeHead(303, {
    ...SECURITY_HEADERS,
    location,
    "cache-control": "no-store",
    ...(cookies.length > 0 ? { "set-cookie": cookies } : {}),
  });
  response.end();
}

/**
 * Refuses a request that changes something unless the app's own pages sent it: a browser names
 * the page's origin on every such request, and another site's page cannot claim this one's.
 */
export function fromOwnPages(request: IncomingMessage, origin: string): void {
  if (request.headers.origin !== origin) throw new Refused(403, "origin");
}

/**
 * Refuses a read another site's page asked for: a browser names the page's origin on such a read
 * when it is another site's, and names none, or this one, when it is the app's own page.
 */
export function fromNoOtherSite(request: IncomingMessage, origin: string): void {
  const named = request.headers.origin;
  if (named !== undefined && named !== origin) throw new Refused(403, "origin");
}

/** The request's JSON body, refusing one over `BODY_LIMIT_BYTES` or not JSON. */
export async function jsonBody(request: IncomingMessage): Promise<unknown> {
  if (!(request.headers["content-type"] ?? "").startsWith("application/json")) {
    throw new Refused(415, "media_type");
  }
  const chunks: Buffer[] = [];
  let bytes = 0;
  for await (const chunk of request) {
    if (!(chunk instanceof Buffer)) throw new Refused(400, "body");
    bytes += chunk.byteLength;
    if (bytes > BODY_LIMIT_BYTES) throw new Refused(413, "too_large");
    chunks.push(chunk);
  }
  try {
    return JSON.parse(Buffer.concat(chunks).toString("utf8")) as unknown;
  } catch {
    throw new Refused(400, "body");
  }
}
