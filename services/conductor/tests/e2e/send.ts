// How the generated clients reach the engine: each path is resolved against the platform's address
// a call names, with the credential it carries as `Authorization: Bearer`, and the answer read as
// the generated types describe it: its status, its JSON, and its headers.

/** A call's options: `fetch`'s, the platform's address, and the bearer credential, if any. The
 * generated functions take them as optional, so a call without the address fails here. */
export interface Sent extends RequestInit {
  readonly platform?: string;
  readonly bearer?: string;
}

/** Sends a generated request and reads its answer. */
export async function send<T>(path: string, init: Sent): Promise<T> {
  const { platform, bearer, ...request } = init;
  if (platform === undefined) throw new TypeError(`a call to ${path} needs the platform's address`);
  const headers = new Headers(request.headers);
  if (bearer !== undefined) headers.set("authorization", `Bearer ${bearer}`);
  const answer = await fetch(new URL(path, platform), { ...request, headers });
  const text = await answer.text();
  const data: unknown = text === "" ? undefined : JSON.parse(text);
  return { data, status: answer.status, headers: answer.headers } as T;
}
