// The console's own words for the platform's terms, and for moments relative to today.

import { describe, expect, it } from "vite-plus/test";

import {
  capitalized,
  counted,
  credentialWords,
  effectWords,
  listWords,
  providerName,
  signInWith,
  todayWords,
  travelWords,
  whenWords,
} from "./words.ts";

describe("the console's words", () => {
  it("name a provider by name when known, else by its host", () => {
    expect(providerName("https://accounts.google.com")).toBe("Google");
    expect(signInWith("https://accounts.google.com")).toBe("Sign in with Google");
    expect(providerName("http://localhost:5556/dex")).toBe("localhost:5556");
    expect(signInWith("http://localhost:5556/dex")).toBe("Sign in at localhost:5556");
    expect(providerName("not an address")).toBe("not an address");
  });

  it("say what an endpoint does, where a fact travels and what a key is", () => {
    expect([effectWords("write"), effectWords("read")]).toEqual([
      "Changes something",
      "Only looks",
    ]);
    expect(travelWords("body")).toBe("In what it sends");
    expect(travelWords("elsewhere")).toBe("elsewhere");
    expect([credentialWords("bearer"), credentialWords(null)]).toEqual(["API token", "Key"]);
  });

  it("list and count as a sentence does", () => {
    expect([
      listWords([]),
      listWords(["a"]),
      listWords(["a", "b"]),
      listWords(["a", "b", "c"]),
    ]).toEqual(["", "a", "a and b", "a, b and c"]);
    expect([counted(1, "change"), counted(3, "change")]).toEqual(["1 change", "3 changes"]);
    expect(capitalized("today at 09:46")).toBe("Today at 09:46");
  });

  it("say a moment relative to today", () => {
    const now = new Date("2026-12-18T11:24:00Z");
    expect(whenWords("2026-12-18T09:46:00Z", now, "UTC")).toBe("today at 09:46");
    expect(whenWords("2026-12-10T16:04:00Z", now, "UTC")).toBe("Dec 10 at 16:04");
    expect(todayWords(now, "UTC")).toBe("Friday, December 18");
  });
});
