// The test app's server, holding its end user as an app's server does: the ID token Dex's password
// grant makes for the test app, traded through `@aikuora/xor/client` for a platform token with the
// secret the project admin was shown once when they added the app, and traded again a minute
// before that token expires. The browser takes no part, since this end user's sign-in is not what
// the test is about.
import { exchange } from "@aikuora/xor/client";
import type { PlatformToken } from "@aikuora/xor/client";

import type { DexUser } from "./browser.ts";

/** How long before its platform token expires the app trades again. */
const AHEAD_MS = 60_000;

/** A client of Dex's: its id and its secret there. */
export interface DexClient {
  id: string;
  secret: string;
}

/** An ID token Dex makes for `client` of `user`, through its password grant, at `issuer`. */
async function idToken(issuer: string, client: DexClient, user: DexUser): Promise<string> {
  const form = { grant_type: "password", username: user.email, password: user.password };
  const answer = await fetch(`${issuer}/token`, {
    method: "POST",
    headers: {
      authorization: `Basic ${Buffer.from(`${client.id}:${client.secret}`).toString("base64")}`,
    },
    body: new URLSearchParams({ ...form, scope: "openid" }),
  });
  const granted: unknown = await answer.json();
  const token = typeof granted === "object" && granted !== null && Reflect.get(granted, "id_token");
  if (answer.status !== 200 || typeof token !== "string") {
    throw new Error(`Dex's password grant answered ${answer.status}`);
  }
  return token;
}

export class TestApp {
  readonly platform: string;
  readonly project: string;
  readonly issuer: string;
  readonly client: DexClient;
  readonly user: DexUser;
  private secret: string | undefined;
  private signedIn: Promise<string> | undefined;
  private trading: Promise<PlatformToken> | undefined;

  constructor(
    at: { platform: string; project: string; issuer: string },
    client: DexClient,
    user: DexUser,
  ) {
    this.platform = at.platform;
    this.project = at.project;
    this.issuer = at.issuer;
    this.client = client;
    this.user = user;
  }

  /** Keeps the app's secret the project admin was shown when they added it. */
  given(secret: string): void {
    this.secret = secret;
  }

  /** The end user's current platform token, traded once and again only when it is about to
   * expire, however many calls ask for it at once. */
  readonly token = async (): Promise<string> => {
    const kept = this.trading;
    if (kept === undefined) return (await this.trade()).token;
    const current = await kept;
    if (current.expiresAt.getTime() - Date.now() > AHEAD_MS) return current.token;
    // The first call to find it expiring trades again; the others wait for that same trade.
    const next = this.trading;
    return (await (next !== undefined && next !== kept ? next : this.trade())).token;
  };

  private trade(): Promise<PlatformToken> {
    const trading = this.exchanged();
    this.trading = trading;
    return trading;
  }

  /** A platform token traded now for the end user's ID token, whatever token the app holds. */
  async exchanged(): Promise<PlatformToken> {
    if (this.secret === undefined) throw new Error("the project admin has not added the app yet");
    const app = { clientId: this.client.id, secret: this.secret };
    this.signedIn ??= idToken(this.issuer, this.client, this.user);
    const at = { platform: this.platform, project: this.project };
    return exchange({ ...at, idToken: await this.signedIn, app });
  }
}
