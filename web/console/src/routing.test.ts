// Where the browser lands back from a sign-in, as console reads it: an act to perform, or one of
// the platform's refusals, each with words of its own.
import { describe, expect, it } from "vite-plus/test";

import { isReason, refusalOf } from "./invitation/refusals.ts";
import { landingOf } from "./router.tsx";

describe("a landing", () => {
  it("carries the act or the refusal the platform put in the address", () => {
    expect(landingOf({ act: "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40" })).toEqual({
      act: "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40",
      refused: undefined,
    });
    expect(landingOf({ refused: "not-admin" })).toEqual({ act: undefined, refused: "not-admin" });
    expect(landingOf({ act: "", refused: 7 })).toEqual({ act: undefined, refused: undefined });
  });

  it("knows every reason the platform gives, and no other", () => {
    for (const reason of ["sign-in", "provider", "not-admin", "limited", "act"]) {
      expect(isReason(reason)).toBe(true);
    }
    expect(isReason("toString")).toBe(false);
    expect(isReason("unknown")).toBe(false);
  });

  it("leads back to the console only when the person is still signed in", () => {
    expect(refusalOf("act").retry).toBe("console");
    expect(refusalOf("not-admin").retry).toBe("sign-in");
    expect(refusalOf("not-admin").title).toBe("This account can’t open this console");
  });
});
