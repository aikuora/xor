// The app's server against a stand-in provider and a stand-in platform: the sign-in by the code
// flow with PKCE and the session behind its cookie; the exchange, with the app's secret read from
// its file each time, its renewal a minute before the platform token expires and the ID token's
// renewal; the relay of the session's stream; signing out, which revokes; and that no token or
// secret ever reaches the browser or the log.
import { writeFile } from "node:fs/promises";

import { afterEach, describe, expect, it } from "vite-plus/test";

import { SESSION_COOKIE, SIGN_IN_COOKIE, SIGN_IN_FAILED, SIGN_IN_UNAVAILABLE } from "./routes.ts";
import {
  APP_SECRET,
  CLIENT_ID,
  CLIENT_SECRET,
  EMAIL,
  SESSION,
  basic,
  cleanUp,
  cookieOf,
  kept,
  signIn,
  standInPlatform,
  standInProvider,
  startApp,
} from "./testing.ts";
import type { PlatformStandIn, ProviderStandIn, Running } from "./testing.ts";

afterEach(cleanUp);

async function setUp(): Promise<{
  provider: ProviderStandIn;
  platform: PlatformStandIn;
  app: Running;
}> {
  const provider = await standInProvider();
  const platform = await standInPlatform();
  return { provider, platform, app: await startApp(provider, platform) };
}

const MESSAGE = "7d2b8c1e-4f3a-4b6d-9e1f-2a3b4c5d6e7f";

/** A message to the assistant, as the app's pages send it. */
function message(app: Running, cookie: string, id = MESSAGE): Promise<Response> {
  return app.browse("/api/messages", {
    method: "POST",
    cookie,
    headers: { origin: app.address, "content-type": "application/json" },
    body: JSON.stringify({ id, text: "add a note hello" }),
  });
}

function signOut(app: Running, cookie: string, origin = app.address): Promise<Response> {
  return app.browse("/sign-out", { method: "POST", cookie, headers: { origin } });
}

async function who(app: Running, cookie: string): Promise<unknown> {
  return JSON.parse(await app.read(await app.browse("/api/me", { cookie })));
}

describe("signing in at the provider", () => {
  it("sends the browser there by the code flow with PKCE, for an ID token and a refresh token", async () => {
    const { provider, app } = await setUp();
    const started = await app.browse("/sign-in");
    expect(started.status).toBe(303);
    const to = new URL(started.headers.get("location") ?? "");
    expect(`${to.origin}${to.pathname}`).toBe(`${provider.issuer}/auth`);
    expect(Object.fromEntries(to.searchParams)).toMatchObject({
      client_id: CLIENT_ID,
      redirect_uri: `${app.address}/callback`,
      response_type: "code",
      scope: "openid email offline_access",
      code_challenge_method: "S256",
    });
    for (const name of ["state", "nonce", "code_challenge"]) {
      expect(to.searchParams.get(name)).toMatch(/^[\w-]{43}$/);
    }
    expect(started.headers.getSetCookie()[0]).toMatch(
      /^__Host-notes_sign_in=[\w-]{43}; Path=\/; Secure; HttpOnly; SameSite=Lax;/,
    );
  });

  it("keeps the person in a session behind an HttpOnly cookie that holds only its id", async () => {
    const { provider, app } = await setUp();
    expect(await who(app, "")).toEqual({ provider: "Dex", person: null });
    const cookie = await signIn(app, provider);
    expect(cookie).toMatch(/^__Host-notes_session=[\w-]{43}$/);
    expect(await who(app, cookie)).toEqual({ provider: "Dex", person: { email: EMAIL } });
    expect(await who(app, `${SESSION_COOKIE}=${"A".repeat(43)}`)).toMatchObject({ person: null });
  });

  it("opens no session for a callback with another state, without its cookie, or used twice", async () => {
    const { provider, app } = await setUp();
    const started = await app.browse("/sign-in");
    const authorization = new URL(started.headers.get("location") ?? "");
    const code = provider.code(authorization);
    const state = authorization.searchParams.get("state") ?? "";
    const pending = cookieOf(started, SIGN_IN_COOKIE);
    const other = await app.browse(`/callback?code=${code}&state=other`, { cookie: pending });
    // The pending sign-in was spent by the refused callback, so its own state finds nothing now.
    const twice = await app.browse(`/callback?code=${code}&state=${state}`, { cookie: pending });
    const bare = await app.browse(`/callback?code=${code}&state=${state}`);
    for (const refused of [other, twice, bare]) {
      expect(refused.status).toBe(303);
      expect(refused.headers.get("location")).toBe(SIGN_IN_FAILED);
      expect(cookieOf(refused, SESSION_COOKIE)).toBe("");
    }
  });

  it("ends on a page that says sign-in failed when the provider refused it", async () => {
    const { provider, app } = await setUp();
    const started = await app.browse("/sign-in");
    const state = new URL(started.headers.get("location") ?? "").searchParams.get("state");
    const pending = cookieOf(started, SIGN_IN_COOKIE);
    const denied = `/callback?error=access_denied&state=${state ?? ""}`;
    const refused = await app.browse(denied, { cookie: pending });
    expect(refused.headers.get("location")).toBe(SIGN_IN_FAILED);
    expect(cookieOf(refused, SESSION_COOKIE)).toBe("");
    const page = await app.browse(SIGN_IN_FAILED);
    expect(page.headers.get("content-type")).toMatch(/^text\/html/);
    expect(provider.given).toEqual([]);
  });

  it("answers a page, not JSON, when the provider cannot be reached, and asks it again later", async () => {
    const { provider, app } = await setUp();
    provider.down = true;
    const unreached = await app.browse("/sign-in");
    expect(unreached.status).toBe(303);
    expect(unreached.headers.get("location")).toBe(SIGN_IN_UNAVAILABLE);
    expect(unreached.headers.getSetCookie()).toEqual([]);
    const page = await app.browse(SIGN_IN_UNAVAILABLE);
    expect(page.headers.get("content-type")).toMatch(/^text\/html/);
    provider.down = false;
    const reached = await app.browse("/sign-in");
    expect(new URL(reached.headers.get("location") ?? "").pathname).toBe("/auth");
  });
});

describe("the platform token", () => {
  it("is traded for the ID token as the app, with the secret its file holds at each exchange", async () => {
    const { provider, platform, app } = await setUp();
    const cookie = await signIn(app, provider);
    expect((await message(app, cookie)).status).toBe(202);
    const [traded] = platform.takenAt("/token");
    expect(traded?.authorization).toBe(basic(CLIENT_ID, APP_SECRET));
    const form = new URLSearchParams(traded?.body);
    expect(form.get("grant_type")).toBe("urn:ietf:params:oauth:grant-type:token-exchange");
    expect(form.get("subject_token_type")).toBe("urn:ietf:params:oauth:token-type:id_token");
    expect(provider.given).toContain(form.get("subject_token"));
    const sent = platform.takenAt(`/sessions/${SESSION}/messages`);
    expect(sent.map((taken) => taken.authorization)).toEqual(["Bearer platform-token-1"]);

    // A minute before that token expires the app trades again, reading the file again.
    await writeFile(app.secretFile, "");
    app.later(platform.lifetimeS * 1000);
    const unset = await message(app, cookie);
    expect(unset.status).toBe(503);
    expect(await app.read(unset)).toBe('{"error":"not_set_up"}');
    await writeFile(app.secretFile, APP_SECRET);
    expect((await message(app, cookie)).status).toBe(202);
    expect(platform.takenAt("/token").map((taken) => taken.authorization)).toEqual([
      basic(CLIENT_ID, APP_SECRET),
      basic(CLIENT_ID, APP_SECRET),
    ]);
  });

  it("is traded again a minute before it expires, and not before", async () => {
    const { provider, platform, app } = await setUp();
    platform.lifetimeS = 120;
    const cookie = await signIn(app, provider);
    await message(app, cookie);
    app.later(59_000);
    await message(app, cookie);
    expect(platform.takenAt("/token")).toHaveLength(1);
    app.later(2_000);
    await message(app, cookie);
    expect(platform.takenAt("/token")).toHaveLength(2);
    const sent = platform
      .takenAt(`/sessions/${SESSION}/messages`)
      .map((taken) => taken.authorization);
    expect(sent).toEqual([
      "Bearer platform-token-1",
      "Bearer platform-token-1",
      "Bearer platform-token-2",
    ]);
  });

  it("is traded for an ID token renewed with the refresh token once that one is about to expire", async () => {
    const { provider, platform, app } = await setUp();
    provider.lifetimeS = 90;
    platform.lifetimeS = 60 * 10;
    const cookie = await signIn(app, provider);
    await message(app, cookie);
    expect(provider.refreshes).toBe(0);
    app.later(9 * 60_000 + 1);
    expect((await message(app, cookie)).status).toBe(202);
    expect(provider.refreshes).toBe(1);
    const trades = platform
      .takenAt("/token")
      .map((taken) => new URLSearchParams(taken.body).get("subject_token"));
    expect(trades).toHaveLength(2);
    expect(trades[1]).not.toBe(trades[0]);
    expect(provider.given).toContain(trades[1]);
  });

  it("ends the session once the platform refuses it, as after a sign-out in another app", async () => {
    const { provider, platform, app } = await setUp();
    const cookie = await signIn(app, provider);
    platform.refusing = true;
    const refused = await message(app, cookie);
    expect(refused.status).toBe(401);
    expect(refused.headers.getSetCookie()[0]).toMatch(
      /^__Host-notes_session=; Path=\/; Secure; HttpOnly; SameSite=Lax; Max-Age=0/,
    );
    expect(await who(app, cookie)).toMatchObject({ person: null });
  });
});

describe("the session's events", () => {
  it("reach the browser from the app's server, which reads the platform's stream with the bearer token", async () => {
    const { provider, platform, app } = await setUp();
    platform.frames = [
      kept(1, { type: "message", id: MESSAGE, text: "hello" }),
      kept(2, { type: "answer", text: "Done.", finish: "stop" }),
    ];
    const cookie = await signIn(app, provider);
    const events = await app.browse("/api/events", { cookie });
    expect(events.status).toBe(200);
    expect(events.headers.get("content-type")).toBe("text/event-stream; charset=utf-8");
    const [first, second] = await app.frames(events, 2);
    expect(first).toBe(
      `id: 1\ndata: ${JSON.stringify({ type: "event", event: { seq: 1, turn: 1, at: "2026-12-22T10:00:00Z", event: { type: "message", id: MESSAGE, text: "hello" } } })}`,
    );
    expect(second).toMatch(/^id: 2\ndata: \{"type":"event"/);
    const [streamed] = platform.takenAt(`/sessions/${SESSION}/stream`);
    expect(streamed?.authorization).toBe("Bearer platform-token-1");
  });

  it("start after the event the browser's Last-Event-ID names", async () => {
    const { provider, platform, app } = await setUp();
    platform.frames = [kept(6, { type: "turn_ended", reason: "answered" })];
    const cookie = await signIn(app, provider);
    const events = await app.browse("/api/events", { cookie, headers: { "last-event-id": "5" } });
    expect(await app.frames(events, 1)).toEqual([expect.stringMatching(/^id: 6\n/)]);
  });

  it("are refused to another site's page, and to a browser signed out", async () => {
    const { provider, app } = await setUp();
    const cookie = await signIn(app, provider);
    const other = await app.browse("/api/events", {
      cookie,
      headers: { origin: "https://elsewhere.example" },
    });
    expect(other.status).toBe(403);
    expect((await app.browse("/api/events")).status).toBe(401);
  });
});

describe("signing out", () => {
  it("revokes every platform token of the person as the app, and ends the session", async () => {
    const { provider, platform, app } = await setUp();
    const cookie = await signIn(app, provider);
    await message(app, cookie);
    const out = await signOut(app, cookie);
    expect(out.status).toBe(200);
    expect(out.headers.getSetCookie()[0]).toMatch(/^__Host-notes_session=; .*Max-Age=0/);
    const [revoked] = platform.takenAt("/token/revoke");
    expect(revoked?.authorization).toBe(basic(CLIENT_ID, APP_SECRET));
    expect(new URLSearchParams(revoked?.body).get("token")).toBe("platform-token-1");
    expect(await who(app, cookie)).toMatchObject({ person: null });
    expect((await message(app, cookie)).status).toBe(401);
  });

  it("trades once to name the person when nothing was traded yet, so their ID token stops too", async () => {
    const { provider, platform, app } = await setUp();
    const cookie = await signIn(app, provider);
    await signOut(app, cookie);
    expect(platform.takenAt("/token")).toHaveLength(1);
    expect(new URLSearchParams(platform.takenAt("/token/revoke")[0]?.body).get("token")).toBe(
      "platform-token-1",
    );
  });

  it("is refused to another site's page, which keeps the person signed in", async () => {
    const { provider, platform, app } = await setUp();
    const cookie = await signIn(app, provider);
    expect((await signOut(app, cookie, "https://elsewhere.example")).status).toBe(403);
    expect((await signOut(app, cookie, "")).status).toBe(403);
    expect(platform.takenAt("/token/revoke")).toHaveLength(0);
    expect(await who(app, cookie)).toMatchObject({ person: { email: EMAIL } });
  });
});

describe("a message from the pages", () => {
  it("is taken only from the app's own pages, as JSON with a UUID and some text", async () => {
    const { provider, app } = await setUp();
    const cookie = await signIn(app, provider);
    const post = (headers: Record<string, string>, body: string) =>
      app.browse("/api/messages", { method: "POST", cookie, headers, body });
    const own = { origin: app.address, "content-type": "application/json" };
    expect((await post({ ...own, origin: "https://elsewhere.example" }, "{}")).status).toBe(403);
    expect((await post({ origin: app.address }, "{}")).status).toBe(415);
    expect((await post(own, JSON.stringify({ id: "1", text: "hi" }))).status).toBe(400);
    expect((await post(own, JSON.stringify({ id: MESSAGE, text: " " }))).status).toBe(400);
    expect((await post(own, "x".repeat(70_000))).status).toBe(413);
  });
});

describe("what the browser and the log get", () => {
  it("never holds a token or a secret: the provider's, the platform's or the app's", async () => {
    const { provider, platform, app } = await setUp();
    platform.frames = [kept(1, { type: "answer", text: "Done.", finish: "stop" })];
    const cookie = await signIn(app, provider);
    await who(app, cookie);
    await app.read(await message(app, cookie));
    await app.frames(await app.browse("/api/events", { cookie }), 1);
    await app.read(await signOut(app, cookie));
    await app.read(await app.browse("/"));
    const seen = [...app.answered, ...app.logged].join("\n");
    const secrets = [...provider.given, ...platform.issued, APP_SECRET, CLIENT_SECRET];
    expect(secrets.length).toBeGreaterThan(5);
    for (const secret of secrets) expect(seen).not.toContain(secret);
    expect(app.logged.some((line) => line.includes('"path":"/callback"'))).toBe(true);
    expect(app.logged.join("\n")).not.toContain("code=");
  });

  it("serves the pages under a policy of their own files only, with Trusted Types", async () => {
    const { app } = await setUp();
    for (const path of ["/", "/signed-out", "/assets/app.js"]) {
      const page = await app.browse(path);
      expect(page.headers.get("content-security-policy")).toContain("script-src 'self'");
      expect(page.headers.get("content-security-policy")).toContain(
        "require-trusted-types-for 'script'; trusted-types 'none'",
      );
      expect(page.headers.get("x-frame-options")).toBe("DENY");
    }
    expect(await app.read(await app.browse("/signed-out"))).toBe(
      "<!doctype html><title>Notes</title>",
    );
    expect((await app.browse("/assets/app.js")).headers.get("cache-control")).toContain(
      "immutable",
    );
    expect((await app.browse("/api/nothing")).status).toBe(404);
  });
});
