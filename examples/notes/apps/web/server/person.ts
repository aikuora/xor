// One signed-in person as the app's server holds them: the platform token it trades for their ID
// token with the app's secret, which it reads from its file at each exchange, so a secret the
// project admin gives the app again is used at once; the platform client that carries that token
// on every call; their one session with the agent; the approvals of the writes it asks for, read
// and answered as them; and their signing out, which revokes every platform token of theirs.
import { readFile } from "node:fs/promises";

import { PlatformError, TokenRefused, client, exchange, revoke } from "@aikuora/xor/client";
import type { App, Approval, Client, PlatformToken, Sent, Streamed } from "@aikuora/xor/client";

import type { Provider, SignedIn } from "./provider.ts";
import { SignedOut, Tokens } from "./tokens.ts";

/** The agent of the project the app talks to. */
export const AGENT = "assistant";

/** The status the platform refuses a platform token with. */
const TOKEN_REFUSED = 401;

/** Where the person's platform is, and the app as the project lists it. */
export interface AppAt {
  readonly platform: string;
  readonly project: string;
  readonly clientId: string;
  readonly appSecretFile: string;
}

/** The app has no secret, or one the project does not take: the project admin gives it one. */
export class NotSetUp extends Error {
  constructor(options?: ErrorOptions) {
    super("the app has no secret the project takes", options);
    this.name = "NotSetUp";
  }
}

/** The app as it authenticates to the platform, with the secret its file holds now. */
async function appOf(at: AppAt): Promise<App> {
  let secret: string;
  try {
    secret = (await readFile(at.appSecretFile, "utf8")).trim();
  } catch (error) {
    throw new NotSetUp({ cause: error });
  }
  if (secret === "") throw new NotSetUp();
  return { clientId: at.clientId, secret };
}

/** The error a token route's or a call's failure stands for, as the app's routes tell them apart. */
export function meaningOf(error: unknown): unknown {
  if (error instanceof TokenRefused) {
    return error.error === "invalid_client" ? new NotSetUp({ cause: error }) : signedOut(error);
  }
  if (error instanceof PlatformError && error.status === TOKEN_REFUSED) return signedOut(error);
  return error;
}

function signedOut(cause: unknown): SignedOut {
  return new SignedOut("the platform refused the person's token", { cause });
}

/** What `call` answers, or the error its failure stands for in the app's routes. */
async function meant<T>(call: () => Promise<T>): Promise<T> {
  try {
    return await call();
  } catch (error) {
    throw meaningOf(error);
  }
}

function trade(at: AppAt, idToken: string): Promise<PlatformToken> {
  return meant(async () =>
    exchange({ platform: at.platform, project: at.project, idToken, app: await appOf(at) }),
  );
}

export class Person {
  readonly email: string;
  readonly #at: AppAt;
  readonly #tokens: Tokens;
  readonly #xor: Client;
  #session: Promise<string> | undefined;

  constructor(signed: SignedIn, at: AppAt, provider: Provider, now: () => number = Date.now) {
    this.email = signed.email;
    this.#at = at;
    this.#tokens = new Tokens(signed.tokens, {
      trade: (idToken) => trade(at, idToken),
      refresh: (refreshToken) => provider.refreshed(refreshToken),
      now,
    });
    this.#xor = client({ platform: at.platform, project: at.project, token: this.#tokens.current });
  }

  /** The person's session with the agent, opened at its first use, once. */
  session(): Promise<string> {
    if (this.#session === undefined) {
      this.#session = this.#xor.sessions.open(AGENT).catch((error: unknown) => {
        this.#session = undefined;
        throw meaningOf(error);
      });
    }
    return this.#session;
  }

  /** Sends `text` to the agent by the id `id`, so sending it again never starts a second turn. */
  async send(text: string, id: string): Promise<Sent> {
    const session = await this.session();
    return meant(() => this.#xor.send(session, text, id));
  }

  /** Where the approval `id` of the person's stands, with the tree it is shown in. */
  approval(id: string): Promise<Approval> {
    return meant(() => this.#xor.approvals.read(id));
  }

  /** Answers the approval `id` with the action `node` of the tree of version `version`. */
  answer(id: string, node: string, version: number): Promise<Approval> {
    return meant(() => this.#xor.approvals.answer(id, node, version));
  }

  /** The session's stream after the event `after`, until `signal` aborts. */
  async stream(after: number, signal: AbortSignal): Promise<AsyncIterable<Streamed>> {
    return this.#xor.stream(await this.session(), after, { signal });
  }

  /** Revokes every platform token of the person, and every ID token of theirs issued until now. */
  signOut(): Promise<void> {
    const { platform, project } = this.#at;
    return meant(async () =>
      revoke({ platform, project, token: await this.#tokens.any(), app: await appOf(this.#at) }),
    );
  }
}
