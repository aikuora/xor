// What the platform's answers mean for the person: each system with what it may do, what waits
// and where its key stands, what needs them, and which moment the project is in.

import { describe, expect, it } from "vite-plus/test";

import { GRANT, approved, firstVisit, waitingFirst } from "./testing.ts";
import { momentOf, needsOf, splitUse, systemsOf, waitingActions } from "./model.ts";

describe("a project's systems", () => {
  it("draw what the first version asks, waiting, before anything is approved", () => {
    const project = firstVisit();
    const [notes] = systemsOf(project);
    expect(notes).toMatchObject({
      name: "notes",
      host: "api.notes.example",
      credential: "bearer",
      keyState: "none",
      actions: [],
      reach: "pending",
    });
    expect(notes?.waiting).toEqual([
      {
        tool: "add_note",
        description: "Adds a note.",
        endpoint: {
          connector: "notes",
          name: "create",
          method: "POST",
          path: "/notes",
          effect: "write",
          facts: { text: "body" },
        },
        grant: null,
      },
    ]);
  });

  it("are blocked once approved without a key, and live with one", () => {
    expect(systemsOf(approved(false))[0]?.reach).toBe("blocked");
    const [live] = systemsOf(approved(true));
    expect(live?.reach).toBe("live");
    expect(live?.actions.map((action) => action.grant)).toEqual([GRANT.id]);
  });

  it("wait again when a new version changes what was approved", () => {
    const project = approved(true);
    project.waiting = {
      ...waitingFirst(),
      version: 2,
      changes: [
        {
          kind: "endpoint",
          connector: "notes",
          name: "create",
          method: "POST",
          path: "/v2/notes",
          effect: "write",
          facts: { text: "body" },
        },
      ],
    };
    project.grants = [{ ...GRANT, applies: false }];
    const [notes] = systemsOf(project);
    expect(notes?.actions).toEqual([]);
    expect(notes?.waiting[0]?.endpoint.path).toBe("/v2/notes");
    expect(notes?.reach).toBe("pending");
  });

  it("ask nothing of a use whose Grant still applies", () => {
    expect(waitingActions(approved(true))).toEqual([]);
  });

  it("are off once every action is revoked", () => {
    const project = approved(true);
    project.grants = [];
    expect(systemsOf(project)[0]?.reach).toBe("off");
  });
});

describe("what needs the project admin", () => {
  it("is the version to review on the first visit", () => {
    const project = firstVisit();
    const needs = needsOf(project, systemsOf(project));
    expect(needs).toEqual([{ kind: "review", version: 1, changes: 3, systems: ["notes"] }]);
    expect(momentOf(project, needs)).toBe("first");
  });

  it("is the key, once the version is approved", () => {
    const project = approved(false);
    const needs = needsOf(project, systemsOf(project));
    expect(needs).toEqual([{ kind: "key", system: "notes", revoked: false }]);
    expect(momentOf(project, needs)).toBe("needs");
  });

  it("is a revoked key named as revoked", () => {
    const project = approved(true);
    project.connectors = [
      {
        connector: "notes",
        state: "revoked",
        credential_id: GRANT.id,
        entered_at: null,
        entered_by: null,
      },
    ];
    expect(needsOf(project, systemsOf(project))).toEqual([
      { kind: "key", system: "notes", revoked: true },
    ]);
  });

  it("is nothing on a normal day, and the project is empty before its first version", () => {
    const project = approved(true);
    expect(momentOf(project, needsOf(project, systemsOf(project)))).toBe("normal");
    expect(momentOf({ ...project, waiting: null }, [])).toBe("empty");
  });
});

describe("a use", () => {
  it("splits at its first dot", () => {
    expect(splitUse("notes.create")).toEqual({ connector: "notes", name: "create" });
    expect(splitUse("notes")).toEqual({ connector: "notes", name: "" });
  });
});
