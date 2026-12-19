// Each version as Versions lists it, and what the inbox keeps as done.

import { describe, expect, it } from "vite-plus/test";

import { doneOf } from "../inbox/inbox.tsx";
import { approved, firstVisit } from "../project/testing.ts";
import { changeWords, versionState } from "./versions-page.tsx";

describe("a version", () => {
  it("says each change in one line", () => {
    const [connector, endpoint, tool] = firstVisit().versions[0]?.changes ?? [];
    expect(
      [connector, endpoint, tool].map((change) => (change ? changeWords(change) : "")),
    ).toEqual([
      "Reach notes at api.notes.example",
      "notes.create: POST /notes (write)",
      "add_note uses notes.create",
    ]);
  });

  it("runs while it is the newest active one, and is replaced after", () => {
    const [version] = firstVisit().versions;
    if (version === undefined) throw new Error("the sample has a version");
    expect(versionState(version, true)).toEqual({ status: "success", label: "Running" });
    expect(versionState(version, false)).toEqual({ status: "neutral", label: "Replaced" });
    expect(versionState({ ...version, state: "refused" }, true)).toEqual({
      status: "failure",
      label: "Refused",
    });
  });
});

describe("what was done", () => {
  it("is each approval and each key entered, newest first, by who did it", () => {
    const project = approved(true);
    expect(doneOf(project)).toEqual([
      { key: "knotes", kind: "key", title: "You entered notes’s key", at: "2026-12-19T09:52:00Z" },
      { key: "v1", kind: "approval", title: "You approved version 1", at: "2026-12-19T09:46:00Z" },
    ]);
    project.person = { ...project.person, id: "someone-else" };
    expect(doneOf(project)[0]?.title).toBe("Another project admin entered notes’s key");
  });
});
