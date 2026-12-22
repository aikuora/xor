// What the server's tests run it against, each on a free port of this machine: a stand-in
// provider that signs a person in by the code flow with PKCE and renews their ID token, a
// stand-in platform that trades, revokes and answers the session routes, and the app's server
// itself, with every line it logs and every byte it answers a browser kept.
import { createHash } from "node:crypto";
import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import type { IncomingMessage, Server, ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { Assets } from "./assets.ts";
import type { Config } from "./config.ts";
import { provider } from "./provider.ts";
import { SESSION_COOKIE, SIGN_IN_COOKIE, handler } from "./routes.ts";

export const PROJECT = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
export const SESSION = "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f";
export const CLIENT_ID = "notes-web";
export const CLIENT_SECRET = "client-secret-at-the-provider";
export const APP_SECRET = "app-secret-the-project-admin-was-shown";
export const EMAIL = "visitor@xor.example";

type Handler = (request: IncomingMessage, response: ServerResponse, body: string) => void;

const servers: Server[] = [];
const folders: string[] = [];

/** Stops every server the tests started, and removes every folder they wrote. */
export async function cleanUp(): Promise<void> {
  for (const server of servers.splice(0)) {
    server.closeAllConnections();
    server.close();
  }
  await Promise.all(folders.splice(0).map((folder) => rm(folder, { recursive: true })));
}

/** Starts `server` on a free port of this machine; its address. */
async function addressOf(server: Server): Promise<string> {
  servers.push(server);
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  return `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
}

/** A stand-in answering each request with `handle`, once its whole body arrived. */
function listening(handle: Handler): Promise<string> {
  return addressOf(
    createServer(async (request, response) => {
      const chunks: Buffer[] = [];
      for await (const chunk of request) chunks.push(Buffer.from(chunk));
      handle(request, response, Buffer.concat(chunks).toString());
    }),
  );
}

export function json(response: ServerResponse, status: number, body: unknown): void {
  response.writeHead(status, { "content-type": "application/json" });
  response.end(JSON.stringify(body));
}

function encoded(value: unknown): string {
  return Buffer.from(JSON.stringify(value)).toString("base64url");
}

/** The app's HTTP Basic, as a token endpoint reads it. */
export function basic(id: string, secret: string): string {
  return `Basic ${Buffer.from(`${id}:${secret}`).toString("base64")}`;
}

/** Whether `authorization` is HTTP Basic of `id` and `secret`, each form-encoded or not. */
function isBasic(authorization: string | undefined, id: string, secret: string): boolean {
  const pair = Buffer.from((authorization ?? "").replace(/^Basic /, ""), "base64").toString();
  const at = pair.indexOf(":");
  const decoded = (text: string) => decodeURIComponent(text.replaceAll("+", " "));
  return at > 0 && decoded(pair.slice(0, at)) === id && decoded(pair.slice(at + 1)) === secret;
}

export class ProviderStandIn {
  issuer = "";
  /** Every ID token and refresh token it gave, and every code it made. */
  readonly given: string[] = [];
  /** How long each ID token it makes lasts, in seconds. */
  lifetimeS = 3600;
  refreshes = 0;
  /** Whether it answers every request 503, as a provider out of reach does. */
  down = false;
  readonly #codes = new Map<string, { nonce: string; challenge: string }>();

  /** A code the browser comes back with, for the sign-in that sent `authorization`. */
  code(authorization: URL): string {
    const code = `code-${this.given.length}`;
    const nonce = authorization.searchParams.get("nonce") ?? "";
    const challenge = authorization.searchParams.get("code_challenge") ?? "";
    this.#codes.set(code, { nonce, challenge });
    this.given.push(code);
    return code;
  }

  #tokens(nonce?: string): Record<string, unknown> {
    const now = Math.floor(Date.now() / 1000);
    const claims = { iss: this.issuer, sub: "visitor", aud: CLIENT_ID, iat: now, email: EMAIL };
    const header = encoded({ alg: "RS256", typ: "JWT" });
    const body = encoded({ ...claims, exp: now + this.lifetimeS, ...(nonce ? { nonce } : {}) });
    const idToken = `${header}.${body}.${Buffer.from(`signed-${this.given.length}`).toString("base64url")}`;
    const refreshToken = `refresh-${this.given.length}`;
    this.given.push(idToken, refreshToken);
    return {
      access_token: `provider-access-${this.given.length}`,
      token_type: "Bearer",
      id_token: idToken,
      refresh_token: refreshToken,
    };
  }

  readonly handle: Handler = (request, response, body) => {
    if (this.down) {
      json(response, 503, { error: "temporarily_unavailable" });
      return;
    }
    if (request.url === "/.well-known/openid-configuration") {
      json(response, 200, {
        issuer: this.issuer,
        authorization_endpoint: `${this.issuer}/auth`,
        token_endpoint: `${this.issuer}/token`,
        jwks_uri: `${this.issuer}/keys`,
        response_types_supported: ["code"],
        id_token_signing_alg_values_supported: ["RS256"],
      });
      return;
    }
    if (!isBasic(request.headers.authorization, CLIENT_ID, CLIENT_SECRET)) {
      json(response, 401, { error: "invalid_client" });
      return;
    }
    const form = new URLSearchParams(body);
    if (form.get("grant_type") === "refresh_token") {
      this.refreshes += 1;
      json(response, 200, this.#tokens());
      return;
    }
    const asked = this.#codes.get(form.get("code") ?? "");
    const verifier = createHash("sha256")
      .update(form.get("code_verifier") ?? "")
      .digest("base64url");
    if (asked === undefined || verifier !== asked.challenge) {
      json(response, 400, { error: "invalid_grant" });
      return;
    }
    this.#codes.delete(form.get("code") ?? "");
    json(response, 200, this.#tokens(asked.nonce));
  };
}

export async function standInProvider(): Promise<ProviderStandIn> {
  const standIn = new ProviderStandIn();
  standIn.issuer = await listening(standIn.handle);
  return standIn;
}

/** A request the stand-in platform took: its path, its `Authorization` and its body. */
export interface Taken {
  readonly path: string;
  readonly authorization: string;
  readonly body: string;
}

const ROUTES = `/v1/projects/${PROJECT}`;

export class PlatformStandIn {
  address = "";
  readonly taken: Taken[] = [];
  /** Every platform token it issued. */
  readonly issued: string[] = [];
  /** How long each platform token lasts, in seconds. */
  lifetimeS = 900;
  /** Whether it refuses the session routes' token, as once the person signed out. */
  refusing = false;
  /** The frames its stream writes, then holds open. */
  frames: string[] = [];
  /** How it answers a person's route other than the session routes; 404 unless a test sets it. */
  answering: Handler | undefined;

  takenAt(route: string): Taken[] {
    return this.taken.filter((taken) => taken.path === `${ROUTES}${route}`);
  }

  #token(response: ServerResponse): void {
    const token = `platform-token-${this.issued.length + 1}`;
    this.issued.push(token);
    response.writeHead(200, { "content-type": "application/json", "cache-control": "no-store" });
    response.end(
      JSON.stringify({
        access_token: token,
        issued_token_type: "urn:ietf:params:oauth:token-type:access_token",
        token_type: "Bearer",
        expires_in: this.lifetimeS,
      }),
    );
  }

  #person(request: IncomingMessage, response: ServerResponse, body: string): void {
    const path = request.url ?? "";
    if (this.answering !== undefined && !path.startsWith(`${ROUTES}/sessions`)) {
      this.answering(request, response, body);
    } else if (path === `${ROUTES}/sessions`) json(response, 201, { id: SESSION });
    else if (path.endsWith("/messages")) json(response, 202, { seq: 1 });
    else if (path.endsWith("/stream")) {
      response.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-store" });
      for (const frame of this.frames) response.write(frame);
    } else json(response, 404, { error: "not found" });
  }

  readonly handle: Handler = (request, response, body) => {
    const path = request.url ?? "";
    const authorization = request.headers.authorization ?? "";
    this.taken.push({ path, authorization, body });
    const app = isBasic(authorization, CLIENT_ID, APP_SECRET);
    if (path === `${ROUTES}/token` || path === `${ROUTES}/token/revoke`) {
      if (!app) json(response, 401, { error: "invalid_client" });
      else if (path.endsWith("/revoke")) json(response, 200, {});
      else this.#token(response);
      return;
    }
    if (this.refusing || !this.issued.some((token) => authorization === `Bearer ${token}`)) {
      json(response, 401, { error: "invalid_token" });
      return;
    }
    this.#person(request, response, body);
  };
}

export async function standInPlatform(): Promise<PlatformStandIn> {
  const standIn = new PlatformStandIn();
  standIn.address = await listening(standIn.handle);
  return standIn;
}

/** A durable event's frame, as the platform's stream writes it. */
export function kept(seq: number, event: Record<string, unknown>): string {
  const data = JSON.stringify({ seq, turn: 1, at: "2026-12-22T10:00:00Z", event });
  return `id: ${seq}\ndata: ${data}\n\n`;
}

/** The app's server, with what it logged and every answer a browser got from it. */
export interface Running {
  readonly address: string;
  readonly secretFile: string;
  readonly logged: string[];
  /** Every header and body the app answered, as a browser received them. */
  readonly answered: string[];
  /** Moves the server's clock by `ms`. */
  later(ms: number): void;
  /** Asks the app as a browser on its pages does, keeping the headers it answered. */
  browse(path: string, init?: RequestInit & { cookie?: string }): Promise<Response>;
  /** An answer's body, kept. */
  read(answer: Response): Promise<string>;
  /** The first `count` frames of an answer's stream, kept, after which the browser leaves it. */
  frames(answer: Response, count: number): Promise<string[]>;
}

async function written(name: string, text: string, folder: string): Promise<string> {
  const path = join(folder, name);
  await writeFile(path, text);
  return path;
}

/** A folder of the test's own, with built pages and the app's secret file. */
async function folderOfPages(): Promise<{ assets: string; secretFile: string }> {
  const folder = await mkdtemp(join(tmpdir(), "notes-web-"));
  folders.push(folder);
  const assets = join(folder, "dist");
  await mkdir(join(assets, "assets"), { recursive: true });
  await written("index.html", "<!doctype html><title>Notes</title>", assets);
  await written("app.js", "export {};", join(assets, "assets"));
  return { assets, secretFile: await written("app-secret", `${APP_SECRET}\n`, folder) };
}

/** A server on a free port whose handler is set once its address is known. */
async function serving(): Promise<{
  address: string;
  set(handle: ReturnType<typeof handler>): void;
}> {
  let handle: ReturnType<typeof handler> | undefined;
  const address = await addressOf(createServer((request, response) => handle?.(request, response)));
  return { address, set: (given) => (handle = given) };
}

/** A browser on the app's pages, keeping every header and body the app answered. */
function browser(address: string, answered: string[]): Pick<Running, "browse" | "read" | "frames"> {
  return {
    async browse(path, init = {}) {
      const { cookie, ...rest } = init;
      const headers = new Headers(rest.headers);
      if (cookie !== undefined) headers.set("cookie", cookie);
      const answer = await fetch(new URL(path, address), { ...rest, headers, redirect: "manual" });
      answered.push(JSON.stringify([...answer.headers]));
      return answer;
    },
    async read(answer) {
      const text = await answer.text();
      answered.push(text);
      return text;
    },
    async frames(answer, count) {
      const reader = answer.body?.pipeThrough(new TextDecoderStream()).getReader();
      let text = "";
      while (reader !== undefined && text.split("\n\n").length <= count) {
        const { done, value } = await reader.read();
        if (done) break;
        text += value;
      }
      await reader?.cancel();
      answered.push(text);
      return text.split("\n\n").slice(0, count);
    },
  };
}

/** The app's server, against `provider` and `platform`. */
export async function startApp(
  provider_: ProviderStandIn,
  platform: PlatformStandIn,
): Promise<Running> {
  const { assets, secretFile } = await folderOfPages();
  const { address, set } = await serving();
  const config: Config = {
    address: new URL(address),
    port: 0,
    platform: platform.address,
    project: PROJECT,
    issuer: new URL(provider_.issuer),
    issuerBase: new URL(provider_.issuer),
    provider: "Dex",
    clientId: CLIENT_ID,
    clientSecret: CLIENT_SECRET,
    appSecretFile: secretFile,
    assets,
  };
  let shift = 0;
  const logged: string[] = [];
  const answered: string[] = [];
  const log = (line: Record<string, string | number>) => logged.push(JSON.stringify(line));
  const now = () => Date.now() + shift;
  set(handler({ config, provider: provider(config), assets: new Assets(assets), log, now }));
  const later = (ms: number) => (shift += ms);
  return { address, secretFile, logged, answered, later, ...browser(address, answered) };
}

/** The value of the cookie `name` an answer sets, as `name=value` for the next request. */
export function cookieOf(answer: Response, name: string): string {
  const set = answer.headers.getSetCookie().find((cookie) => cookie.startsWith(`${name}=`));
  return set?.split(";")[0] ?? "";
}

/** Signs the stand-in provider's person in to the app, as a browser does; their session's cookie. */
export async function signIn(app: Running, provider_: ProviderStandIn): Promise<string> {
  const started = await app.browse("/sign-in");
  const authorization = new URL(started.headers.get("location") ?? "");
  const code = provider_.code(authorization);
  const state = authorization.searchParams.get("state") ?? "";
  const back = await app.browse(`/callback?code=${code}&state=${state}`, {
    cookie: cookieOf(started, SIGN_IN_COOKIE),
  });
  return cookieOf(back, SESSION_COOKIE);
}
