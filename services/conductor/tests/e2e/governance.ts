// A governance client the installer registered, as a test drives it with no browser: its person's
// sign-in through `authorize` with PKCE (S256) and its own `state`, through the project's provider,
// back to its loopback redirect address, which is read and never reached; the one-time code traded
// for a governance token; and each act asked with that token and performed with the code of a
// sign-in of its own. Every token, code and verifier it makes is kept, for the search for secrets.
import { createHash, randomBytes } from "node:crypto";

import { askAct, performAct, tradeCode } from "./generated/governance.ts";
import type { Act, ActPayload, ActRequest, performActResponse } from "./generated/governance.ts";
import { Jar, locationOf } from "./providers.ts";
import type { Provider } from "./providers.ts";

/** The client the test's stack registers, and the redirect address it signs in with: on the
 * loopback, which matches on any port, so the registered one names none. */
export const CLIENT = "e2e";
const REDIRECT = "http://127.0.0.1:9/callback";
/** `XOR_CONDUCTOR_GOVERNANCE_CLIENTS` for the test's stack. */
export const CLIENTS = JSON.stringify([
  { id: CLIENT, redirect_uris: ["http://127.0.0.1/callback"] },
]);

/** Every governance token, one-time code and PKCE verifier the test's sign-ins made, the
 * providers' codes among them. */
export interface Made {
  readonly tokens: string[];
  readonly codes: string[];
  readonly verifiers: string[];
}

/** Where a sign-in is made: the platform and the project, and what it made. */
export interface At {
  readonly platform: string;
  readonly project: string;
  readonly made: Made;
}

/** What a sign-in asks besides the client's own: whom to sign in, and an invitation it redeems or
 * an act it is made for. */
export interface Asked {
  readonly login_hint?: string;
  readonly invitation?: string;
  readonly act?: string;
}

/** Where a sign-in sent the browser back: its code, or its refusal and reason; and the verifier of
 * its challenge. */
export interface Back {
  readonly code?: string;
  readonly error?: string;
  readonly reason?: string;
  readonly verifier: string;
}

/** 32 random bytes, unpadded base64url: a verifier (RFC 7636, section 4.1) or a `state`. */
function random(): string {
  return randomBytes(32).toString("base64url");
}

/** The answer at the client's redirect address, once its `state` is the sign-in's. */
function backAt(location: string, state: string, verifier: string, made: Made): Back {
  const query = new URL(location).searchParams;
  if (query.get("state") !== state) throw new Error(`${location} carries another state`);
  const code = query.get("code") ?? undefined;
  if (code !== undefined) made.codes.push(code);
  const error = query.get("error") ?? undefined;
  const reason = query.get("reason") ?? undefined;
  return { verifier, code, error, reason };
}

/** A sign-in through `provider`, from `authorize` to the client's redirect address, which is read
 * without following it. */
export async function signedIn(at: At, asked: Asked, provider: Provider): Promise<Back> {
  const verifier = random();
  at.made.verifiers.push(verifier);
  const state = random();
  const query = new URLSearchParams({
    client_id: CLIENT,
    redirect_uri: REDIRECT,
    state,
    code_challenge: createHash("sha256").update(verifier).digest("base64url"),
    code_challenge_method: "S256",
    ...asked,
  });
  const jar = new Jar();
  const authorize = `${at.platform}/v1/projects/${at.project}/authorize?${query}`;
  const started = await jar.fetch(authorize);
  if (started.status !== 303) throw new Error(`authorize answered ${started.status}`);
  const first = locationOf(started, authorize);
  if (first.startsWith(REDIRECT)) return backAt(first, state, verifier, at.made);
  const callback = await provider(jar, first, `${at.platform}/v1/sign-in/callback`);
  const providerCode = new URL(callback).searchParams.get("code");
  if (providerCode !== null) at.made.codes.push(providerCode);
  const completed = await jar.fetch(callback);
  if (completed.status !== 303) throw new Error(`the callback answered ${completed.status}`);
  return backAt(locationOf(completed, callback), state, verifier, at.made);
}

/** The governance token `back`'s code trades for. */
export async function traded(at: At, back: Back): Promise<string> {
  if (back.code === undefined) throw new Error(`the sign-in was refused: ${back.reason}`);
  const trade = {
    grant_type: "authorization_code" as const,
    code: back.code,
    redirect_uri: REDIRECT,
    client_id: CLIENT,
    code_verifier: back.verifier,
  };
  const answer = await tradeCode(at.project, trade, { platform: at.platform });
  if (answer.status !== 200) throw new Error(`tradeCode answered ${answer.status}`);
  at.made.tokens.push(answer.data.access_token);
  return answer.data.access_token;
}

/** How a project admin signs in: through their provider, as `hint` there when it takes one, and
 * the first time redeeming an invitation. */
export interface SignIn {
  readonly provider: Provider;
  readonly hint?: string;
  readonly invitation?: string;
}

/** A project admin signed in as the governance client. */
export class Governor {
  readonly at: At;
  readonly signIn: SignIn;
  readonly token: string;
  /** Every governance answer this person was given, for the searches. */
  readonly answers: string[];

  private constructor(at: At, signIn: SignIn, token: string, answers: string[]) {
    this.at = at;
    this.signIn = signIn;
    this.token = token;
    this.answers = answers;
  }

  /** Signs in as the governance client as `signIn` says, and trades the code. */
  static async in(at: At, signIn: SignIn, answers: string[]): Promise<Governor> {
    const token = await traded(at, await signedIn(at, asked(signIn), signIn.provider));
    return new Governor(at, signIn, token, answers);
  }

  /** A governance call's options: the platform, this person's token, and where answers go. */
  get as(): { platform: string; bearer: string; kept: string[] } {
    return { platform: this.at.platform, bearer: this.token, kept: this.answers };
  }

  /** Asks for `request`, signs in again for it, and performs it with that sign-in's code and
   * what `payload` adds for the act asked; the perform's answer, refused or not. */
  async act(
    request: ActRequest,
    payload: (act: Act) => Promise<ActPayload> = () => Promise.resolve({}),
  ): Promise<performActResponse> {
    const ask = await askAct(this.at.project, request, this.as);
    if (ask.status !== 201) throw new Error(`askAct answered ${ask.status}`);
    const act = ask.data;
    const hint = asked({ provider: this.signIn.provider, hint: this.signIn.hint });
    const back = await signedIn(this.at, { ...hint, act: act.id }, this.signIn.provider);
    if (back.code === undefined) throw new Error(`the act's sign-in was refused: ${back.reason}`);
    const proof = { code: back.code, code_verifier: back.verifier };
    return performAct(this.at.project, act.id, { ...(await payload(act)), ...proof }, this.as);
  }
}

/** What a sign-in asks the platform for `signIn`: its hint and its invitation, when it has them. */
function asked({ hint, invitation }: SignIn): Asked {
  return {
    ...(hint === undefined ? {} : { login_hint: hint }),
    ...(invitation === undefined ? {} : { invitation }),
  };
}
