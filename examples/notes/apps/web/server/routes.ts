// The app's server's routes. The browser reaches only these, with the app's cookie: signing in at
// the provider and coming back, who is signed in, a message to the agent, the session's events, an
// approval of a write it asks for and its answer, and signing out; every other address is one of
// the built pages. A route that changes something takes a request only from the app's own pages,
// and none answers a token or a secret.
import type { IncomingMessage, ServerResponse } from "node:http";

import { AnswerRefused, PlatformError, TurnUnderWay } from "@aikuora/xor/client";

import type { Assets } from "./assets.ts";
import type { Config } from "./config.ts";
import { Refused, answer, fromNoOtherSite, fromOwnPages, jsonBody, redirect } from "./http.ts";
import type { Log } from "./log.ts";
import { NotSetUp, Person, meaningOf } from "./person.ts";
import { CALLBACK_PATH, SignInFailed, pending } from "./provider.ts";
import type { Pending, Provider } from "./provider.ts";
import { afterOf, opened, relay } from "./relay.ts";
import { Sessions } from "./sessions.ts";
import { SignedOut } from "./tokens.ts";

/** How long a person stays signed in to the app, while their refresh token renews their ID token. */
export const SESSION_LIFETIME_MS = 12 * 60 * 60 * 1000;

/** How long a person may take to sign in at the provider. */
export const SIGN_IN_LIFETIME_MS = 10 * 60 * 1000;

/**
 * The cookies of a signed-in person's session and of a sign-in under way, which their prefix keeps
 * to this host, sent over a secure connection, for the whole site.
 */
export const SESSION_COOKIE = "__Host-notes_session";
export const SIGN_IN_COOKIE = "__Host-notes_sign_in";

/** The browser's own routes, under which no page lives. */
const API = "/api/";

/** The pages a sign-in that did not finish leads to: one failed, or the provider out of reach. */
export const SIGN_IN_FAILED = "/sign-in-failed";
export const SIGN_IN_UNAVAILABLE = "/sign-in-unavailable";

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** What the server is made of. */
export interface Parts {
  readonly config: Config;
  readonly provider: Provider;
  readonly assets: Assets;
  readonly log: Log;
  readonly now?: () => number;
}

interface State extends Parts {
  readonly people: Sessions<Person>;
  readonly signIns: Sessions<Pending>;
  readonly now: () => number;
}

interface Call {
  readonly request: IncomingMessage;
  readonly response: ServerResponse;
  readonly url: URL;
}

type Route = (state: State, call: Call) => Promise<void>;

/** Sends the browser to the provider; to a page that says so when the provider is out of reach. */
async function signIn(state: State, { response }: Call): Promise<void> {
  const kept = pending();
  let location: URL;
  try {
    location = await state.provider.authorization(kept);
  } catch (error) {
    state.log({ failed: nameOf(error) });
    redirect(response, SIGN_IN_UNAVAILABLE, []);
    return;
  }
  redirect(response, location.href, [state.signIns.start(kept)]);
}

/**
 * The provider's answer to a sign-in: once, with the sign-in's cookie, it starts the person's
 * session; anything else ends on a page that says the sign-in failed.
 */
async function callback(state: State, { request, response, url }: Call): Promise<void> {
  const cookies = [state.signIns.cleared()];
  const found = state.signIns.find(request.headers.cookie);
  if (found === undefined) {
    state.log({ refused: "sign-in" });
    redirect(response, SIGN_IN_FAILED, cookies);
    return;
  }
  state.signIns.end(found.id);
  try {
    const signed = await state.provider.signedIn(url, found.kept);
    cookies.push(state.people.start(new Person(signed, state.config, state.provider, state.now)));
  } catch (error) {
    if (!(error instanceof SignInFailed)) throw error;
    state.log({ refused: "sign-in" });
    redirect(response, SIGN_IN_FAILED, cookies);
    return;
  }
  redirect(response, "/", cookies);
}

async function signOut(state: State, { request, response }: Call): Promise<void> {
  fromOwnPages(request, state.config.address.origin);
  const found = state.people.find(request.headers.cookie);
  if (found !== undefined) {
    state.people.end(found.id);
    // The session is over either way, and the browser holds no token, so a revocation the
    // platform could not take is told only to the log.
    await found.kept.signOut().catch((error: unknown) => state.log({ failed: nameOf(error) }));
  }
  answer(response, 200, {}, { "set-cookie": state.people.cleared() });
}

async function me(state: State, { request, response }: Call): Promise<void> {
  const found = state.people.find(request.headers.cookie);
  const person = found === undefined ? null : { email: found.kept.email };
  answer(response, 200, { provider: state.config.provider, person });
}

/** A message the browser sends: the id it made for it, and its text. */
function messageOf(body: unknown): { id: string; text: string } {
  if (typeof body !== "object" || body === null) throw new Refused(400, "body");
  const id: unknown = Reflect.get(body, "id");
  const text: unknown = Reflect.get(body, "text");
  if (typeof id !== "string" || !UUID.test(id) || typeof text !== "string" || text.trim() === "") {
    throw new Refused(400, "body");
  }
  return { id, text };
}

/** Acts as the person the request's cookie names; their session ends once they are signed out. */
async function asPerson(
  state: State,
  call: Call,
  act: (person: Person) => Promise<void>,
): Promise<void> {
  const found = state.people.find(call.request.headers.cookie);
  if (found === undefined) throw new SignedOut("no session");
  try {
    await act(found.kept);
  } catch (error) {
    if (error instanceof SignedOut) state.people.end(found.id);
    throw error;
  }
}

async function message(state: State, call: Call): Promise<void> {
  fromOwnPages(call.request, state.config.address.origin);
  const { id, text } = messageOf(await jsonBody(call.request));
  await asPerson(state, call, async (person) => {
    answer(call.response, 202, { seq: (await person.send(text, id)).seq });
  });
}

async function events(state: State, call: Call): Promise<void> {
  fromNoOtherSite(call.request, state.config.address.origin);
  await asPerson(state, call, async (person) => {
    const leaving = new AbortController();
    call.response.on("close", () => leaving.abort());
    const after = afterOf(call.request.headers["last-event-id"]);
    const stream = await person.stream(after, leaving.signal);
    opened(call.response);
    await relay(stream, call.response, leaving.signal).catch((error: unknown) => {
      if (!leaving.signal.aborted) throw meaningOf(error);
    });
  });
}

/** An approval's path: its id, then `/answer` where the person answers it. */
const APPROVAL_PATH =
  /^\/api\/approvals\/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})(\/answer)?$/i;

/** The longest node id the platform takes in an answer. */
const NODE_MAX = 128;
/** The highest version of a tree, which the platform counts in 32 bits. */
const VERSION_MAX = 2 ** 32 - 1;

/** An answer the browser sends: the action node it was shown, and the version of its tree. */
function answerOf(body: unknown): { node: string; version: number } {
  if (typeof body !== "object" || body === null) throw new Refused(400, "body");
  const node: unknown = Reflect.get(body, "node");
  const version: unknown = Reflect.get(body, "tree_version");
  if (typeof node !== "string" || node.length === 0 || node.length > NODE_MAX) {
    throw new Refused(400, "body");
  }
  if (typeof version !== "number" || !Number.isInteger(version) || version < 1) {
    throw new Refused(400, "body");
  }
  if (version > VERSION_MAX) throw new Refused(400, "body");
  return { node, version };
}

/** Acts as the person on one of their approvals; one the platform finds none of is not found. */
async function onApproval(state: State, call: Call, act: (person: Person) => Promise<unknown>) {
  await asPerson(state, call, async (person) => {
    try {
      answer(call.response, 200, await act(person));
    } catch (error) {
      const none = error instanceof PlatformError && error.status === 404;
      throw none ? new Refused(404, "not_found") : error;
    }
  });
}

async function approval(state: State, call: Call, id: string): Promise<void> {
  fromNoOtherSite(call.request, state.config.address.origin);
  await onApproval(state, call, (person) => person.approval(id));
}

async function answering(state: State, call: Call, id: string): Promise<void> {
  fromOwnPages(call.request, state.config.address.origin);
  const { node, version } = answerOf(await jsonBody(call.request));
  await onApproval(state, call, (person) => person.answer(id, node, version));
}

/** The route of an approval's path: reading it, or answering it. */
function approvalRoute(method: string | undefined, path: string): Route | undefined {
  const [, id, answers] = APPROVAL_PATH.exec(path) ?? [];
  if (id === undefined) return undefined;
  if (method === "GET" && answers === undefined) return (state, call) => approval(state, call, id);
  if (method === "POST" && answers !== undefined)
    return (state, call) => answering(state, call, id);
  return undefined;
}

const ROUTES: Readonly<Record<string, Route>> = {
  "GET /sign-in": signIn,
  [`GET ${CALLBACK_PATH}`]: callback,
  "POST /sign-out": signOut,
  "GET /api/me": me,
  "POST /api/messages": message,
  "GET /api/events": events,
};

function nameOf(error: unknown): string {
  return error instanceof Error ? error.name : "unknown";
}

/** The code and status the browser is told for `error`, which never carries its words. */
function refusalOf(error: unknown): Refused {
  if (error instanceof Refused) return error;
  if (error instanceof SignedOut) return new Refused(401, "signed_out");
  if (error instanceof NotSetUp) return new Refused(503, "not_set_up");
  if (error instanceof TurnUnderWay) return new Refused(409, "turn_under_way");
  if (error instanceof AnswerRefused) return new Refused(409, "not_answerable");
  return new Refused(502, "platform");
}

function failed(state: State, { response }: Call, error: unknown): void {
  const refused = refusalOf(error);
  if (refused.status >= 500) state.log({ failed: nameOf(error) });
  if (response.headersSent) {
    response.end();
    return;
  }
  const cookies: Record<string, string> =
    refused.error === "signed_out" ? { "set-cookie": state.people.cleared() } : {};
  answer(response, refused.status, { error: refused.error }, cookies);
}

async function fallback(state: State, { request, response, url }: Call): Promise<void> {
  if (request.method !== "GET" || url.pathname.startsWith(API)) {
    answer(response, 404, { error: "not_found" });
    return;
  }
  state.assets.serve(url.pathname, response);
}

/** The server's handler of every request, which logs each one's method, path and status only. */
export function handler(
  parts: Parts,
): (request: IncomingMessage, response: ServerResponse) => void {
  const now = parts.now ?? Date.now;
  const state: State = {
    ...parts,
    now,
    people: new Sessions<Person>(SESSION_COOKIE, SESSION_LIFETIME_MS, now),
    signIns: new Sessions<Pending>(SIGN_IN_COOKIE, SIGN_IN_LIFETIME_MS, now),
  };
  return (request, response) => {
    const url = new URL(request.url ?? "/", parts.config.address);
    const call = { request, response, url };
    response.on("finish", () => {
      parts.log({ method: request.method ?? "", path: url.pathname, status: response.statusCode });
    });
    const route =
      ROUTES[`${request.method} ${url.pathname}`] ??
      approvalRoute(request.method, url.pathname) ??
      fallback;
    route(state, call).catch((error: unknown) => failed(state, call, error));
  };
}
