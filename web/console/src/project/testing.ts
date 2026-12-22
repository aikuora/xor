// Sample answers of the platform API for the console's tests: the notes project after its first
// deploy, before anything is approved, and the same project once approved with its key entered;
// and the model providers a version declares, each with its key.
import type { Grant, ModelProviderKey, WaitingChanges } from "../api/generated/platform.ts";
import type { ProjectData } from "./data.ts";

export const PROJECT = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
export const ADMIN = "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";
const VERSION = "6f1d2c3b-4a5e-4f60-8172-93a4b5c6d7e8";
const HASH = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

export const TOOL = { name: "add_note", description: "Adds a note.", uses: ["notes.create"] };

export function waitingFirst(description = TOOL.description): WaitingChanges {
  return {
    version_id: VERSION,
    version: 1,
    manifest_hash: HASH,
    changes: [
      { kind: "connector", name: "notes", host: "api.notes.example", credential: "bearer" },
      {
        kind: "endpoint",
        connector: "notes",
        name: "create",
        method: "POST",
        path: "/notes",
        effect: "write",
        facts: { text: "body" },
      },
      { kind: "tool", name: "add_note", uses: ["notes.create"] },
    ],
    tools: [{ ...TOOL, description }],
  };
}

export const GRANT: Grant = {
  id: "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d",
  tool: "add_note",
  connector: "notes",
  endpoint: "create",
  method: "POST",
  path: "/notes",
  effect: "write",
  host: "api.notes.example",
  credential: "bearer",
  facts: { text: "body" },
  applies: true,
};

/** A declared model provider, with its key entered, revoked or still needed. */
export function modelProvider(
  name: string,
  kind: ModelProviderKey["kind"],
  key: ModelProviderKey["key"],
): ModelProviderKey {
  if (key === "needed") {
    return { name, kind, key, credential_id: null, entered_at: null, entered_by: null };
  }
  return {
    name,
    kind,
    key,
    credential_id: "7d4a0f3e-8c5b-4a1d-9e0f-4b3c2d1e0f9a",
    entered_at: "2026-12-19T10:05:00Z",
    entered_by: ADMIN,
  };
}

/** The notes project right after its first deploy: one version waits, nothing is approved. */
export function firstVisit(): ProjectData {
  return {
    id: PROJECT,
    name: "notes",
    person: {
      id: ADMIN,
      issuer: "https://accounts.google.com",
      subject: "248289761001",
      expiresAt: "2026-12-19T22:00:00Z",
    },
    waiting: waitingFirst(),
    grants: [],
    connectors: [
      {
        connector: "notes",
        state: "none",
        credential_id: null,
        entered_at: null,
        entered_by: null,
      },
    ],
    models: [modelProvider("anthropic", "anthropic", "needed")],
    versions: [
      {
        version_id: VERSION,
        version: 1,
        state: "active",
        refusal: null,
        deployed_at: "2026-12-19T09:30:00Z",
        changes: waitingFirst().changes,
        approved_by: null,
        approved_at: null,
      },
    ],
    readAt: new Date("2026-12-19T11:24:00Z"),
  };
}

/** The notes project once its first version is approved, with its key entered or not. */
export function approved(keyed: boolean): ProjectData {
  const first = firstVisit();
  const [version] = first.versions;
  return {
    ...first,
    waiting: { ...waitingFirst(), changes: [] },
    grants: [GRANT],
    connectors: [
      keyed
        ? {
            connector: "notes",
            state: "live",
            credential_id: "5c3f9e2d-7b4a-4f0c-9d8e-3a2b1c0d9e8f",
            entered_at: "2026-12-19T09:52:00Z",
            entered_by: ADMIN,
          }
        : {
            connector: "notes",
            state: "none",
            credential_id: null,
            entered_at: null,
            entered_by: null,
          },
    ],
    versions: version
      ? [{ ...version, approved_by: ADMIN, approved_at: "2026-12-19T09:46:00Z" }]
      : [],
  };
}
