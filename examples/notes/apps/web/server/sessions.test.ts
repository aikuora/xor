// The app's sessions: each behind an HttpOnly cookie that holds only a random id, found by that
// cookie alone, never once it ended or expired.
import { describe, expect, it } from "vite-plus/test";

import { Sessions, cookieValue } from "./sessions.ts";

const LIFETIME_MS = 60_000;

describe("a session's cookie", () => {
  it("is Secure and HttpOnly, and sent only by the app's own site", () => {
    const cookie = new Sessions<string>("notes", LIFETIME_MS).start("kept");
    expect(cookie).toMatch(
      /^notes=[\w-]{43}; Path=\/; Secure; HttpOnly; SameSite=Lax; Max-Age=60$/,
    );
    expect(new Sessions<string>("notes", LIFETIME_MS).cleared()).toBe(
      "notes=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0",
    );
  });

  it("holds a new random id for each session, never what the session keeps", () => {
    const sessions = new Sessions<string>("notes", LIFETIME_MS);
    const ids = new Set(Array.from({ length: 100 }, () => sessions.start("an ID token")));
    expect(ids.size).toBe(100);
    for (const cookie of ids) expect(cookie).not.toContain("ID token");
  });
});

describe("a session", () => {
  it("is found by its cookie among others, and not by another name's", () => {
    const sessions = new Sessions<string>("notes", LIFETIME_MS);
    const pair = sessions.start("kept").split(";")[0] ?? "";
    expect(sessions.find(`theme=dark; ${pair}; other=1`)?.kept).toBe("kept");
    expect(sessions.find(pair.replace("notes=", "notes-sign-in="))).toBeUndefined();
    expect(sessions.find(undefined)).toBeUndefined();
    expect(cookieValue("a=1; b=2", "b")).toBe("2");
  });

  it("is found no more once it ended or expired", () => {
    let now = 0;
    const sessions = new Sessions<string>("notes", LIFETIME_MS, () => now);
    const ended = sessions.start("ended").split(";")[0];
    const expiring = sessions.start("expiring").split(";")[0];
    const found = sessions.find(ended);
    if (found === undefined) throw new Error("the session was not found");
    sessions.end(found.id);
    expect(sessions.find(ended)).toBeUndefined();
    now = LIFETIME_MS - 1;
    expect(sessions.find(expiring)?.kept).toBe("expiring");
    now = LIFETIME_MS;
    expect(sessions.find(expiring)).toBeUndefined();
  });
});
