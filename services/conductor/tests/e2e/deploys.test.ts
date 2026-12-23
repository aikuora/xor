// Flow 2, a deploy, through the engine's APIs alone, end to end on one machine: the local stack
// under a Compose project of the test's own, `xor-e2e-<pid>`, removed when it ends. The operator
// creates a project trusting the stack's Dex, as `xor projects create` does, sealing Dex's client
// secret for `vault` itself; it gets a deploy credential and uploads the notes fixture, written by
// the harness, whose version runs with its changes waiting and keeps exactly the fixture's
// manifest; once those changes are approved, an unchanged second deploy has nothing waiting. Each
// step is a test of its own, named for the user it acts as, and goes on from where the one before
// left the stack. `moon run repo:e2e` runs it; it needs Docker.
import { afterAll, beforeAll, describe, expect } from "vite-plus/test";

import type { Fixture } from "./bundle.ts";
import { notes } from "./fixtures/notes.ts";
import { deployed, flow, literal, value } from "./flow.ts";
import type { Change, Version } from "./generated/deploy.ts";
import {
  createDeployCredential,
  createProject,
  sealProviderSecret,
  storeProviderSecret,
} from "./generated/operation.ts";
import { sealed } from "./seal.ts";
import { Stack } from "./stack.ts";

/** What version 1 of the notes fixture asks a project admin to approve: everything it declares
 * that its tools call. */
const NOTES_CHANGES: Change[] = [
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
  {
    kind: "endpoint",
    connector: "notes",
    name: "list",
    method: "GET",
    path: "/notes",
    effect: "read",
    facts: {},
  },
  { kind: "tool", name: "add_note", uses: ["notes.create"] },
  { kind: "tool", name: "list_notes", uses: ["notes.list"] },
];

interface Run {
  stack: Stack;
  /** The platform's address, the operator's credential, and Dex's issuer and the platform's
   * client there. */
  platform: string;
  operator: string;
  dex: { issuer: string; clientId: string; secret: string };
  project?: string;
  deployer?: string;
}

/** The project, once the step that creates it passed. */
function projectOf(run: Run): string {
  if (run.project === undefined) throw new Error("no project yet");
  return run.project;
}

/** The project and the deploy credential, once the steps that make them passed. */
function made(run: Run): { project: string; deployer: string } {
  if (run.deployer === undefined) throw new Error("no deploy credential yet");
  return { project: projectOf(run), deployer: run.deployer };
}

/** Uploads `fixture`'s bundle with the deploy credential, and reads its version once built. */
function uploaded(run: Run, fixture: Fixture): Promise<Version> {
  const { project, deployer } = made(run);
  return deployed({ platform: run.platform, project, credential: deployer }, fixture);
}

/** Approves version `number`'s changes as a project admin would, by writing, as the superuser, the
 * Grants that approval writes, one per tool and endpoint it uses: approving takes a project
 * admin's fresh sign-in at Dex, which this test does not make. */
async function approved(run: Run, fixture: Fixture, number: number): Promise<void> {
  const uses = fixture.manifest.tools.flatMap((tool) =>
    tool.uses.map((used) => {
      const [name = "", endpoint = ""] = used.split(".");
      const connector = fixture.manifest.connectors.find((each) => each.name === name);
      const declared = connector?.endpoints[endpoint];
      if (connector === undefined || declared === undefined) throw new Error(`no ${used}`);
      const facts = Object.fromEntries(
        Object.entries(declared.facts).map(([fact, how]) => [fact, how.in]),
      );
      const { method, path, effect } = declared;
      const { host, credential } = connector;
      return {
        tool: tool.name,
        connector: name,
        endpoint,
        method,
        path,
        effect,
        host,
        facts,
        credential: credential.kind,
      };
    }),
  );
  await run.stack.sql(
    "postgres",
    `INSERT INTO tool_grant (project_id, tool, connector, endpoint, method, path, effect, version_id,
       manifest_hash, host, credential, facts, approved_at)
     SELECT version.project_id, use.tool, use.connector, use.endpoint, use.method, use.path,
       use.effect, version.id, version.manifest_hash, use.host, use.credential, use.facts, now()
     FROM version, jsonb_to_recordset(${literal(JSON.stringify(uses))}::jsonb) AS use(tool text,
       connector text, endpoint text, method text, path text, effect text, host text,
       credential text, facts jsonb)
     WHERE version.project_id = ${literal(projectOf(run))} AND version.number = ${number}`,
  );
}

describe("deploys", () => {
  const stack = new Stack(`xor-e2e-${process.pid}`);
  let run: Run | undefined;
  const { step } = flow(() => run);

  beforeAll(async () => {
    const printed = await stack.up();
    run = {
      stack,
      platform: value(printed, "platform"),
      operator: value(printed, "operator credential"),
      dex: {
        issuer: value(printed, "issuer"),
        clientId: value(printed, "client id"),
        secret: value(printed, "client secret"),
      },
    };
  });

  afterAll(async () => {
    await stack.down();
  });

  step(
    "the operator creates a project trusting Dex, its client secret sealed for vault",
    async (run) => {
      const as = { platform: run.platform, bearer: run.operator };
      const { issuer, clientId, secret } = run.dex;
      const created = await createProject(
        { name: "notes", oidc: [{ issuer, client_id: clientId }] },
        as,
      );
      if (created.status !== 201) throw new Error(`createProject answered ${created.status}`);
      const project = created.data.id;
      const sealing = await sealProviderSecret(project, { issuer }, as);
      if (sealing.status !== 200) throw new Error(`sealProviderSecret answered ${sealing.status}`);
      const stored = await storeProviderSecret(
        project,
        {
          issuer,
          sealed: await sealed(
            secret,
            { project, purpose: "oidc-client", name: issuer },
            sealing.data,
          ),
        },
        as,
      );
      expect(stored.status).toBe(201);
      const marked = await run.stack.sql(
        "postgres",
        `SELECT client_secret_stored FROM trusted_provider WHERE project_id = ${literal(project)}`,
      );
      expect(marked).toBe("t");
      const kept = await run.stack.sql(
        "vault",
        `SELECT count(*) FROM sealed_credential WHERE project_id = ${literal(project)}
         AND purpose = 'oidc-client' AND name = ${literal(issuer)}`,
      );
      expect(kept).toBe("1");
      run.project = project;
    },
  );

  step(
    "the operator gets a deploy credential, and the deployer's notes fixture runs with its changes waiting",
    async (run) => {
      const project = projectOf(run);
      // A credential naming no person, as a deploy from CI asks for one.
      const issued = await createDeployCredential(
        project,
        {},
        { platform: run.platform, bearer: run.operator },
      );
      if (issued.status !== 201)
        throw new Error(`createDeployCredential answered ${issued.status}`);
      run.deployer = issued.data.credential;
      const first = await uploaded(run, notes);
      expect([first.version, first.state, first.refusal ?? null]).toEqual([1, "active", null]);
      expect(first.changes).toEqual(NOTES_CHANGES);
      const kept = await run.stack.sql(
        "postgres",
        `SELECT manifest::jsonb = ${literal(JSON.stringify(notes.manifest))}::jsonb FROM version
         WHERE project_id = ${literal(project)} AND number = 1`,
      );
      expect(kept).toBe("t");
    },
  );

  step(
    "the deployer's unchanged second deploy has nothing waiting once the first is approved",
    async (run) => {
      await approved(run, notes, 1);
      const second = await uploaded(run, notes);
      expect([second.version, second.state, second.changes]).toEqual([2, "active", []]);
    },
  );
});
