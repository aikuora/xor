// How the generated clients reach the engine: each path is resolved against the platform's address
// a call names, with the credential it carries as `Authorization: Bearer`, asked of its source just
// before each request, so a stream that connects again carries a fresh one; the answer read as the
// generated types describe it, its status, its JSON and its headers, and its text kept where the
// call asks, for the searches; a stream's answer given raw, for the generated reader.

/** What answers the credential a call carries, asked again before each request. */
export type Bearer = string | (() => string | Promise<string>);

/** A call's options: `fetch`'s, the platform's address, the bearer credential, if any, and where
 * to keep the answer's text. The generated functions take them as optional, so a call without the
 * address fails here. */
export interface Sent extends RequestInit {
  readonly platform?: string;
  readonly bearer?: Bearer;
  readonly kept?: string[];
}

/** The URL of `path` on the platform `init` names, and `fetch`'s own options with the bearer. */
async function prepared(path: string, init: Sent): Promise<[URL, RequestInit]> {
  const { platform, bearer, kept: _kept, ...request } = init;
  if (platform === undefined) throw new TypeError(`a call to ${path} needs the platform's address`);
  const headers = new Headers(request.headers);
  if (bearer !== undefined) {
    const credential = typeof bearer === "string" ? bearer : await bearer();
    headers.set("authorization", `Bearer ${credential}`);
  }
  return [new URL(path, platform), { ...request, headers }];
}

/** Sends a generated request and reads its answer. */
export async function send<T>(path: string, init: Sent): Promise<T> {
  const answer = await fetch(...(await prepared(path, init)));
  const text = await answer.text();
  init.kept?.push(text);
  return { data: parsed(text), status: answer.status, headers: answer.headers } as T;
}

/** An answer's JSON, or its text when it is not JSON, such as a proxy's page. */
function parsed(text: string): unknown {
  if (text === "") return undefined;
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return text;
  }
}

/** Sends a generated stream's request and gives its raw answer, which the stream reads as it
 * arrives; it calls this again, with the same options, each time it connects again. */
export async function stream<T>(path: string, init: Sent): Promise<T> {
  return (await fetch(...(await prepared(path, init)))) as T;
}
