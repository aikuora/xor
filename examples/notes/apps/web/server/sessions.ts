// The app's own sessions, each behind an HttpOnly cookie that holds only its random id: what the
// session keeps stays in this server's memory, so the browser never holds a token. The cookie is
// Secure, which browsers also take on `localhost`, so it never travels in clear beyond this
// machine. A session lasts a fixed time from its start, or until it is ended; one that expired is
// never found again.
import { randomBytes } from "node:crypto";

/** The bytes of a session's id, as random as a token. */
const ID_BYTES = 32;

/** The session found for a request: its id and what it keeps. */
export interface Found<T> {
  readonly id: string;
  readonly kept: T;
}

interface Held<T> {
  readonly kept: T;
  readonly until: number;
}

/** The value of `name` in a `Cookie` header, the first if it is there more than once. */
export function cookieValue(header: string | undefined, name: string): string | undefined {
  for (const pair of (header ?? "").split(";")) {
    const at = pair.indexOf("=");
    if (at > 0 && pair.slice(0, at).trim() === name) return pair.slice(at + 1).trim();
  }
  return undefined;
}

export class Sessions<T> {
  readonly #held = new Map<string, Held<T>>();
  readonly #name: string;
  readonly #lifetimeMs: number;
  readonly #now: () => number;

  /** Sessions behind the cookie `name`, each lasting `lifetimeMs`. */
  constructor(name: string, lifetimeMs: number, now: () => number = Date.now) {
    this.#name = name;
    this.#lifetimeMs = lifetimeMs;
    this.#now = now;
  }

  /** Starts a session keeping `kept`; the `Set-Cookie` header that gives the browser its id. */
  start(kept: T): string {
    const now = this.#now();
    for (const [id, held] of this.#held) {
      if (held.until <= now) this.#held.delete(id);
    }
    const id = randomBytes(ID_BYTES).toString("base64url");
    this.#held.set(id, { kept, until: now + this.#lifetimeMs });
    return this.#cookie(id, Math.floor(this.#lifetimeMs / 1000));
  }

  /** The session the request's `Cookie` header names, unless it ended or expired. */
  find(header: string | undefined): Found<T> | undefined {
    const id = cookieValue(header, this.#name);
    if (id === undefined) return undefined;
    const held = this.#held.get(id);
    if (held === undefined) return undefined;
    if (held.until <= this.#now()) {
      this.#held.delete(id);
      return undefined;
    }
    return { id, kept: held.kept };
  }

  /** Ends the session `id`, so its cookie finds nothing from now on. */
  end(id: string): void {
    this.#held.delete(id);
  }

  /** The `Set-Cookie` header that removes the session's cookie from the browser. */
  cleared(): string {
    return this.#cookie("", 0);
  }

  #cookie(value: string, maxAge: number): string {
    return `${this.#name}=${value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=${maxAge}`;
  }
}
