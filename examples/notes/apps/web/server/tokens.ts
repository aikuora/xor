// The platform token of one signed-in person: traded for their ID token with the app's secret, and
// traded again a minute before it expires, once however many calls ask for it at once. The ID token
// is renewed with the refresh token when it is about to expire itself, since no platform token
// outlives the ID token it was traded for.
import type { PlatformToken } from "@aikuora/xor/client";

import type { ProviderTokens } from "./provider.ts";

/** How long before its platform token expires the app trades again. */
export const TRADE_AHEAD_MS = 60_000;

/** How long before the ID token expires the app renews it before trading it. */
export const REFRESH_AHEAD_MS = 60_000;

/** What renews a person's tokens: the exchange, the provider's refresh, and the clock. */
export interface Renewal {
  trade(idToken: string): Promise<PlatformToken>;
  refresh(refreshToken: string): Promise<ProviderTokens>;
  now(): number;
}

/** The person's ID token expired and nothing renews it: they sign in again. */
export class SignedOut extends Error {
  constructor(reason: string, options?: ErrorOptions) {
    super(reason, options);
    this.name = "SignedOut";
  }
}

export class Tokens {
  #provider: ProviderTokens;
  #traded: PlatformToken | undefined;
  #trading: Promise<PlatformToken> | undefined;
  readonly #renewal: Renewal;

  constructor(provider: ProviderTokens, renewal: Renewal) {
    this.#provider = provider;
    this.#renewal = renewal;
  }

  /** The platform token to send now, traded again once it is within a minute of expiring. */
  readonly current = async (): Promise<string> => {
    const traded = this.#traded;
    if (traded !== undefined && traded.expiresAt.getTime() - this.#renewal.now() > TRADE_AHEAD_MS) {
      return traded.token;
    }
    return (await this.#trade()).token;
  };

  /** A platform token of the person, expired or not, to revoke: the last one, or a new one. */
  async any(): Promise<string> {
    return this.#traded?.token ?? (await this.#trade()).token;
  }

  #trade(): Promise<PlatformToken> {
    this.#trading ??= this.#renewed().finally(() => {
      this.#trading = undefined;
    });
    return this.#trading;
  }

  async #renewed(): Promise<PlatformToken> {
    if (this.#provider.expiresAt - this.#renewal.now() <= REFRESH_AHEAD_MS) {
      this.#provider = await this.#refreshed();
    }
    const traded = await this.#renewal.trade(this.#provider.idToken);
    this.#traded = traded;
    return traded;
  }

  async #refreshed(): Promise<ProviderTokens> {
    const { refreshToken } = this.#provider;
    if (refreshToken === undefined) throw new SignedOut("the ID token expired, with no refresh");
    try {
      return await this.#renewal.refresh(refreshToken);
    } catch (error) {
      throw new SignedOut("the provider refused to renew the ID token", { cause: error });
    }
  }
}
