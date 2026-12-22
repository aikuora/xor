// Signing the end user in at the project's provider with oauth4webapi: the authorization code
// flow with PKCE, as a confidential client with its secret in HTTP Basic, and the refresh of the
// ID token with the refresh token `offline_access` gives. Only this server talks to the provider's
// token endpoint, so the browser sees the provider's sign-in page and nothing it answers.
import * as oauth from "oauth4webapi";

import type { Config } from "./config.ts";

/**
 * What the app asks the provider for: the ID token it trades, the email the app shows, and a
 * refresh token to renew that ID token.
 */
export const SCOPES = "openid email offline_access";

/** The path the provider sends the browser back to. */
export const CALLBACK_PATH = "/callback";

/** What a sign-in keeps between sending the browser away and its coming back. */
export interface Pending {
  readonly state: string;
  readonly verifier: string;
  readonly nonce: string;
}

/** What the provider gave for the person: the ID token the app trades, and what renews it. */
export interface ProviderTokens {
  readonly idToken: string;
  /** When the ID token expires, in milliseconds since the epoch. */
  readonly expiresAt: number;
  readonly refreshToken?: string;
}

/** A person once signed in: their provider's tokens and the name the app shows. */
export interface SignedIn {
  readonly tokens: ProviderTokens;
  readonly email: string;
}

/** The provider refused, or answered what the sign-in could not take. */
export class SignInFailed extends Error {
  constructor(cause: unknown) {
    super("the sign-in at the provider failed", { cause });
    this.name = "SignInFailed";
  }
}

/** The provider of the project, as the app's server signs people in at it. */
export interface Provider {
  /** Where to send the browser to sign in, for a sign-in that keeps `pending`. */
  authorization(pending: Pending): Promise<URL>;
  /** The person the provider's answer at the callback, `callback`, signed in. */
  signedIn(callback: URL, pending: Pending): Promise<SignedIn>;
  /** The provider's tokens renewed with `refreshToken`. */
  refreshed(refreshToken: string): Promise<ProviderTokens>;
}

/** A new sign-in's state, its PKCE verifier and its nonce. */
export function pending(): Pending {
  return {
    state: oauth.generateRandomState(),
    verifier: oauth.generateRandomCodeVerifier(),
    nonce: oauth.generateRandomNonce(),
  };
}

/** How oauth4webapi reaches the provider: its own `fetch`, and whether plain HTTP is allowed. */
interface Reaching {
  readonly [oauth.customFetch]: (
    url: string,
    init: oauth.CustomFetchOptions<string, URLSearchParams | undefined>,
  ) => Promise<Response>;
  readonly [oauth.allowInsecureRequests]?: boolean;
}

/** Requests to the issuer's origin sent to the base the server reaches it at instead. */
function reaching({ issuer, issuerBase }: Config): Reaching {
  const reach: Reaching[typeof oauth.customFetch] = (url, init) => {
    const target = new URL(url);
    if (target.origin === issuer.origin) {
      target.protocol = issuerBase.protocol;
      target.host = issuerBase.host;
    }
    return fetch(target, init);
  };
  // oauth4webapi refuses plain HTTP unless told; the configuration takes it only for an issuer on
  // this machine, as in a local run.
  const plain = issuer.protocol === "http:";
  return { [oauth.customFetch]: reach, ...(plain ? { [oauth.allowInsecureRequests]: true } : {}) };
}

function tokensOf(answer: oauth.TokenEndpointResponse, kept?: string): ProviderTokens {
  const claims = oauth.getValidatedIdTokenClaims(answer);
  if (answer.id_token === undefined || claims === undefined) {
    throw new SignInFailed("the provider answered no ID token");
  }
  const refreshToken = answer.refresh_token ?? kept;
  return {
    idToken: answer.id_token,
    expiresAt: claims.exp * 1000,
    ...(refreshToken === undefined ? {} : { refreshToken }),
  };
}

function emailOf(answer: oauth.TokenEndpointResponse): string {
  const claims = oauth.getValidatedIdTokenClaims(answer);
  const email = claims?.email;
  return typeof email === "string" ? email : (claims?.sub ?? "");
}

/** The provider `config` names, its discovery document read once, when first needed. */
export function provider(config: Config): Provider {
  const options = reaching(config);
  const client: oauth.Client = { client_id: config.clientId };
  const auth = oauth.ClientSecretBasic(config.clientSecret);
  const redirect = new URL(CALLBACK_PATH, config.address).href;
  let discovered: Promise<oauth.AuthorizationServer> | undefined;
  const server = (): Promise<oauth.AuthorizationServer> => {
    if (discovered === undefined) {
      const asked = oauth.discoveryRequest(config.issuer, options);
      discovered = asked.then((answer) => oauth.processDiscoveryResponse(config.issuer, answer));
      // A failed discovery is asked again at the next sign-in, not kept.
      discovered.catch(() => (discovered = undefined));
    }
    return discovered;
  };
  return {
    async authorization({ state, verifier, nonce }) {
      const as = await server();
      if (as.authorization_endpoint === undefined) {
        throw new SignInFailed("the provider names no authorization endpoint");
      }
      const url = new URL(as.authorization_endpoint);
      url.search = new URLSearchParams({
        client_id: config.clientId,
        redirect_uri: redirect,
        response_type: "code",
        scope: SCOPES,
        state,
        nonce,
        code_challenge: await oauth.calculatePKCECodeChallenge(verifier),
        code_challenge_method: "S256",
      }).toString();
      return url;
    },
    async signedIn(callback, { state, verifier, nonce }) {
      try {
        const as = await server();
        const parameters = oauth.validateAuthResponse(as, client, callback, state);
        const grant = oauth.authorizationCodeGrantRequest;
        const asked = await grant(as, client, auth, parameters, redirect, verifier, options);
        const answer = await oauth.processAuthorizationCodeResponse(as, client, asked, {
          expectedNonce: nonce,
          requireIdToken: true,
        });
        return { tokens: tokensOf(answer), email: emailOf(answer) };
      } catch (error) {
        throw error instanceof SignInFailed ? error : new SignInFailed(error);
      }
    },
    async refreshed(refreshToken) {
      try {
        const as = await server();
        const asked = await oauth.refreshTokenGrantRequest(as, client, auth, refreshToken, options);
        return tokensOf(await oauth.processRefreshTokenResponse(as, client, asked), refreshToken);
      } catch (error) {
        throw error instanceof SignInFailed ? error : new SignInFailed(error);
      }
    },
  };
}
