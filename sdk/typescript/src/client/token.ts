// Trading an end user's ID token for a platform token, and signing that person out: the platform
// API's token exchange (RFC 8693) and its revocation (RFC 7009), each form-encoded and sent as the
// app itself, with its client id and secret in HTTP Basic (RFC 6749, section 2.3.1). Only a server
// keeps a secret, so they belong on the app's server, never in a browser.

import { exchangeToken, revokeToken } from "../generated/platform.ts";
import type {
  IssuedTokenIssuedTokenType,
  TokenRequestGrantType,
  TokenRequestSubjectTokenType,
} from "../generated/platform.ts";
import { UnexpectedAnswer, tokenRefused } from "./errors.ts";
import { isCount, isFields } from "./events.ts";
import type { PlatformInit } from "./fetch.ts";
import { uuid } from "./ids.ts";

/** The grant and the kinds of token the exchange names (RFC 8693, section 3). */
const TOKEN_EXCHANGE: TokenRequestGrantType = "urn:ietf:params:oauth:grant-type:token-exchange";
const ID_TOKEN: TokenRequestSubjectTokenType = "urn:ietf:params:oauth:token-type:id_token";
const ACCESS_TOKEN: IssuedTokenIssuedTokenType = "urn:ietf:params:oauth:token-type:access_token";

/** The app as the project lists it: its client id at the provider, and the secret it was given. */
export interface App {
  readonly clientId: string;
  readonly secret: string;
}

/** Where to trade an ID token, and as which app. */
export interface ExchangeOptions {
  /** The platform's address, such as `https://xor.acme.example`. */
  readonly platform: string;
  /** The project's id. */
  readonly project: string;
  /** The ID token the project's provider made for the app when it signed the end user in. */
  readonly idToken: string;
  readonly app: App;
}

/** A platform token, and when it expires by this machine's clock: the app trades again before. */
export interface PlatformToken {
  readonly token: string;
  readonly expiresAt: Date;
}

/** Whose platform tokens to revoke, and as which app. */
export interface RevokeOptions {
  readonly platform: string;
  readonly project: string;
  /** A platform token of the person to sign out, traded through this app, expired or not. */
  readonly token: string;
  readonly app: App;
}

/** `text` as `application/x-www-form-urlencoded` writes it, as each half of Basic is first. */
function formEncoded(text: string): string {
  return new URLSearchParams([["", text]]).toString().slice(1);
}

/** The app's HTTP Basic authorization. */
function basic(app: App): string {
  return `Basic ${btoa(`${formEncoded(app.clientId)}:${formEncoded(app.secret)}`)}`;
}

/** A token route's request options: the platform's address, and the app as its authorization. */
function asApp(options: ExchangeOptions | RevokeOptions): PlatformInit {
  return { platform: options.platform, headers: { authorization: basic(options.app) } };
}

/** Whether `data` says it is a bearer access token, as the exchange issues it. */
function isBearer(data: Record<string, unknown>): boolean {
  const { issued_token_type, token_type } = data;
  return (
    issued_token_type === ACCESS_TOKEN &&
    typeof token_type === "string" &&
    token_type.toLowerCase() === "bearer"
  );
}

/** The platform token in an exchange's answer, with its lifetime from now; none when it is not. */
function granted(data: unknown, now: number): PlatformToken | undefined {
  if (!isFields(data) || !isBearer(data)) {
    return undefined;
  }
  const { access_token, expires_in } = data;
  if (typeof access_token !== "string" || access_token === "") {
    return undefined;
  }
  if (!isCount(expires_in)) {
    return undefined;
  }
  return { token: access_token, expiresAt: new Date(now + expires_in * 1000) };
}

/**
 * Trades the ID token the project's provider made for the app for a platform token of the person
 * it names, which lasts as long as the platform's operator set and never past the ID token. A
 * refusal is a
 * `TokenRefused`: `invalid_client` when the app's id and secret are not an app the project lists,
 * `invalid_grant` for any ID token the platform does not take.
 */
export async function exchange(options: ExchangeOptions): Promise<PlatformToken> {
  const project = uuid(options.project, "the project's id");
  const form = {
    grant_type: TOKEN_EXCHANGE,
    subject_token: options.idToken,
    subject_token_type: ID_TOKEN,
  };
  const answer = await exchangeToken(project, form, asApp(options));
  if (answer.status !== 200) {
    throw tokenRefused(answer.status, answer.data);
  }
  const token = granted(answer.data, Date.now());
  if (token === undefined) {
    throw new UnexpectedAnswer(
      "the platform answered an exchange without a bearer token's lifetime",
    );
  }
  return token;
}

/**
 * Signs the person `options.token` names out of the project: every platform token of theirs issued
 * until now stops, in every app, and so does every ID token of theirs issued until now. The
 * platform answers alike whatever the token was; only the app's own id and secret may be refused.
 */
export async function revoke(options: RevokeOptions): Promise<void> {
  const project = uuid(options.project, "the project's id");
  const answer = await revokeToken(project, { token: options.token }, asApp(options));
  if (answer.status !== 200) {
    throw tokenRefused(answer.status, answer.data);
  }
}
