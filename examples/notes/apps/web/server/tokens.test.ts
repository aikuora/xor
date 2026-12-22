// The platform token's renewal: traded once and kept until a minute before it expires, traded
// once however many calls ask at once, and traded for an ID token renewed first when that one is
// about to expire; a person whose ID token nothing renews is signed out.
import { describe, expect, it } from "vite-plus/test";

import type { ProviderTokens } from "./provider.ts";
import { REFRESH_AHEAD_MS, SignedOut, TRADE_AHEAD_MS, Tokens } from "./tokens.ts";

const HOUR_MS = 60 * 60 * 1000;
const LIFETIME_MS = 15 * 60 * 1000;

function renewal(provider: Partial<ProviderTokens> = {}) {
  let now = 0;
  const trades: string[] = [];
  const refreshes: string[] = [];
  const tokens = new Tokens(
    { idToken: "id-1", expiresAt: HOUR_MS, refreshToken: "refresh-1", ...provider },
    {
      trade: async (idToken) => {
        trades.push(idToken);
        return { token: `platform-${trades.length}`, expiresAt: new Date(now + LIFETIME_MS) };
      },
      refresh: async (refreshToken) => {
        refreshes.push(refreshToken);
        if (refreshToken === "refused") throw new Error("invalid_grant");
        return { idToken: `id-${refreshes.length + 1}`, expiresAt: now + HOUR_MS, refreshToken };
      },
      now: () => now,
    },
  );
  return { tokens, trades, refreshes, later: (ms: number) => (now += ms) };
}

describe("a person's platform token", () => {
  it("is traded once, then kept until a minute before it expires", async () => {
    const { tokens, trades, later } = renewal();
    expect(await tokens.current()).toBe("platform-1");
    later(LIFETIME_MS - TRADE_AHEAD_MS - 1);
    expect(await tokens.current()).toBe("platform-1");
    expect(trades).toEqual(["id-1"]);
    later(1);
    expect(await tokens.current()).toBe("platform-2");
    expect(trades).toEqual(["id-1", "id-1"]);
  });

  it("is traded once however many calls ask for it at once", async () => {
    const { tokens, trades } = renewal();
    const asked = await Promise.all([tokens.current(), tokens.current(), tokens.any()]);
    expect(asked).toEqual(["platform-1", "platform-1", "platform-1"]);
    expect(trades).toHaveLength(1);
  });

  it("is traded for an ID token renewed with the refresh token a minute before it expires", async () => {
    const renewing = LIFETIME_MS - TRADE_AHEAD_MS;
    const { tokens, trades, refreshes, later } = renewal({
      expiresAt: renewing + REFRESH_AHEAD_MS,
    });
    await tokens.current();
    later(renewing - 1);
    expect(await tokens.current()).toBe("platform-1");
    expect(refreshes).toEqual([]);
    later(1);
    expect(await tokens.current()).toBe("platform-2");
    expect(refreshes).toEqual(["refresh-1"]);
    expect(trades).toEqual(["id-1", "id-2"]);
  });

  it("signs the person out when their ID token expired and nothing renews it", async () => {
    const without = renewal({ expiresAt: 0, refreshToken: undefined });
    await expect(without.tokens.current()).rejects.toBeInstanceOf(SignedOut);
    const refused = renewal({ expiresAt: 0, refreshToken: "refused" });
    await expect(refused.tokens.current()).rejects.toBeInstanceOf(SignedOut);
    expect(refused.trades).toEqual([]);
  });

  it("names the person for a revocation with the last token, even once it expired", async () => {
    const { tokens, trades, later } = renewal();
    await tokens.current();
    later(LIFETIME_MS * 2);
    expect(await tokens.any()).toBe("platform-1");
    expect(trades).toHaveLength(1);
  });
});
