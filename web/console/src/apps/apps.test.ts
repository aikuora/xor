// A client id checked in the page as the platform takes one and against the project's own list,
// why one was refused, the apps as the platform answers them, who added each app and when, the
// page's title by how many apps sign people in, and what the pages' addresses may say.
import { describe, expect, it } from "vite-plus/test";

import { ADMIN } from "../project/testing.ts";
import {
  CLIENT_ID_MAX_CHARS,
  addRefusal,
  addSearchOf,
  addedWords,
  appsTitle,
  doneSearchOf,
  issuersOf,
  refusalWords,
  shapeRefusal,
  shownDone,
} from "./apps.ts";
import type { TrustedIssuer } from "./apps.ts";

const DEX = "http://localhost:55781/dex";
const GOOGLE = "https://accounts.google.com";

describe("a client id typed in the page", () => {
  it("is taken as the platform takes one: printable, without whitespace, up to 255", () => {
    for (const id of ["notes-web", "284466190312-q8v2k1m4t7r0n3c6.apps.googleusercontent.com"]) {
      expect(shapeRefusal(id)).toBeNull();
    }
    expect(shapeRefusal("é".repeat(CLIENT_ID_MAX_CHARS))).toBeNull();
  });

  it("is refused empty, too long, or with whitespace or a control character in it", () => {
    expect(shapeRefusal("")).toBe("empty");
    expect(shapeRefusal("a".repeat(CLIENT_ID_MAX_CHARS + 1))).toBe("malformed");
    for (const id of ["notes web", " notes-web", "notes-web\n", "notes web", "notes\u0007"]) {
      expect(shapeRefusal(id)).toBe("malformed");
    }
  });

  it("is refused when the project lists it at that provider already, and only there", () => {
    const listed = { issuer: DEX, apps: [{ clientId: "notes-web", addedBy: ADMIN, addedAt: "" }] };
    expect(addRefusal("notes-web", listed)).toBe("listed");
    expect(addRefusal("notes-web", { issuer: GOOGLE, apps: [] })).toBeNull();
    expect(addRefusal("notes web", listed)).toBe("malformed");
  });

  it("says why it was refused, naming the provider by its name", () => {
    expect(refusalWords("taken", "notes-web", DEX)).toBe(
      "Another project already trusts notes-web at localhost:55781. An app signs its users in to one project only.",
    );
    expect(refusalWords("platform", "xor-console", GOOGLE)).toBe(
      "xor-console is how console signs project admins in at Google, not an app. Register the app at Google with a client id of its own.",
    );
    expect(refusalWords("listed", "notes-web", GOOGLE)).toBe(
      "notes-web already signs people in to this project at Google.",
    );
    expect(refusalWords("malformed", "notes web", DEX)).toContain("no spaces");
  });
});

describe("the apps of a project", () => {
  const now = new Date("2026-12-22T11:24:00Z");
  const app = { clientId: "notes-web", addedBy: ADMIN, addedAt: "2026-12-22T09:46:00Z" };

  it("are each issuer's, in the order the platform answered them", () => {
    const answered = {
      issuers: [
        { issuer: GOOGLE, apps: [] },
        { issuer: DEX, apps: [{ client_id: "notes-web", added_by: ADMIN, added_at: app.addedAt }] },
      ],
    };
    expect(issuersOf(answered)).toEqual([
      { issuer: GOOGLE, apps: [] },
      { issuer: DEX, apps: [app] },
    ]);
  });

  it("say who added each app and when", () => {
    expect(addedWords(app, ADMIN, now)).toMatch(/^Added by you, today at \d\d:46$/);
    expect(addedWords({ ...app, addedAt: "2026-12-19T10:05:00Z" }, "someone", now)).toMatch(
      /^Added by another project admin, Dec 19 at \d\d:05$/,
    );
  });

  it("are counted in the page's title, across every provider", () => {
    const issuers = (counts: number[]): TrustedIssuer[] =>
      counts.map((count, index) => ({
        issuer: `https://login${index}.example`,
        apps: Array.from({ length: count }, (_, n) => ({ ...app, clientId: `app-${n}` })),
      }));
    expect(appsTitle("notes", issuers([0, 0]))).toBe("No app signs people in to notes yet.");
    expect(appsTitle("notes", issuers([1, 0]))).toBe("One app signs people in to notes.");
    expect(appsTitle("notes", issuers([2, 1]))).toBe("3 apps sign people in to notes.");
  });
});

describe("the apps' addresses", () => {
  const issuers: TrustedIssuer[] = [
    { issuer: DEX, apps: [{ clientId: "notes-web", addedBy: ADMIN, addedAt: "" }] },
    { issuer: GOOGLE, apps: [] },
  ];

  it("say an act was done only while the list still shows it", () => {
    const added = doneSearchOf({ done: "added", issuer: DEX, client: "notes-web" });
    expect(shownDone(added, issuers)).toEqual({
      kind: "added",
      app: { issuer: DEX, clientId: "notes-web" },
    });
    expect(shownDone({ ...added, done: "removed" }, issuers)).toBeNull();
    const removed = doneSearchOf({ done: "removed", issuer: GOOGLE, client: "notes-web" });
    expect(shownDone(removed, issuers)?.kind).toBe("removed");
    expect(shownDone({ ...removed, done: "added" }, issuers)).toBeNull();
    expect(shownDone({ ...removed, issuer: "https://elsewhere.example" }, issuers)).toBeNull();
  });

  it("carry nothing they do not know", () => {
    expect(doneSearchOf({ done: "approved", issuer: 7, client: "" })).toEqual({
      done: undefined,
      issuer: undefined,
      client: undefined,
    });
    expect(addSearchOf({ issuer: DEX, client: "notes-web", refusal: "listed" })).toEqual({
      issuer: DEX,
      client: "notes-web",
      refusal: undefined,
    });
    expect(addSearchOf({ issuer: DEX, refusal: "taken" }).refusal).toBe("taken");
    expect(addSearchOf({ issuer: DEX, refusal: "platform" }).refusal).toBe("platform");
  });
});
