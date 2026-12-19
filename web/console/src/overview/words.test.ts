// The overview's headline in each of its moments.

import { describe, expect, it } from "vite-plus/test";

import { needsOf, systemsOf } from "../project/model.ts";
import { approved, firstVisit } from "../project/testing.ts";
import { firstWords, needsWords, normalWords, versionWords, waitingWords } from "./words.ts";

describe("the overview's headline", () => {
  it("waits for the person on the first visit", () => {
    const project = firstVisit();
    const words = firstWords(project, systemsOf(project), project.readAt);
    expect(words.title).toBe("notes’s AI is waiting for you.");
    expect(words.lead).toMatch(/^Version 1 was deployed (today|[A-Z][a-z]{2} \d+) at \d\d:\d\d\./);
    expect(words.lead).toContain("It asks to reach notes.");
  });

  it("says what a missing key holds back, and what keeps working", () => {
    const project = approved(false);
    const systems = systemsOf(project);
    const needs = needsOf(project, systems);
    expect(needsWords(project, systems, needs)).toEqual({
      title: "1 thing needs you.",
      lead: "Until you act, notes’s AI can’t reach notes, which has no key.",
    });
    expect(waitingWords(needs)).toBe("1 key");
  });

  it("names the version that waits", () => {
    const project = firstVisit();
    const needs = needsOf(project, systemsOf(project));
    expect(needsWords(project, systemsOf(project), needs).lead).toBe(
      "Until you act, notes’s AI can’t do what version 1 asks.",
    );
    expect(waitingWords(needs)).toBe("Version 1");
    expect(versionWords(project)).toMatchObject({ detail: "3 changes wait for you", waits: true });
  });

  it("is live with nothing waiting on a normal day", () => {
    const project = approved(true);
    const systems = systemsOf(project);
    expect(normalWords(project, systems).title).toBe(
      "notes’s AI is live in 1 system. Nothing needs you.",
    );
    expect(waitingWords([])).toBe("Nothing left undecided");
    expect(versionWords(project)).toMatchObject({ waits: false });
    expect(versionWords(project).detail).toMatch(
      /^Approved (today|[A-Z][a-z]{2} \d+) at \d\d:\d\d\.$/,
    );
  });
});
