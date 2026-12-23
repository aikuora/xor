// Flows 2, 3 and 1 through the engine's APIs alone, end to end on one machine: the local stack
// under a Compose project of the test's own, `xor-e2e-flows-<pid>`, with the governance client the
// test drives registered and a short time for egress to read a model's answer, removed when it
// ends. The operator creates a team project trusting Dex for its end users and makes two people its
// project admins at the team issuer; both sign in as a governance client, with PKCE, the redirect
// read and never followed (`governance.ts`, `providers.ts`); the review setting holds a deploy
// naming its person and one naming no one; the first admin enters both keys sealed in the test and
// adds the test app; its end user asks the agent for a write, which waits with its tree and leaves
// once approved, recorded first, and nothing leaves when the record store refuses or the end user
// rejects. The end user's call to a tool a later deploy adds is refused with 404, recorded with
// their person, until both admins approve it. Throughout, the operator follows the feed, its stream
// cut and resumed (`feed.ts`). An invitation project is then governed through Dex's login form.
// Then come the walls (`walls.ts`), a client reconnecting, `conductor` and `egress` lost mid-answer
// (`agents.ts`), the metering (`usage.ts`) and both keys revoked. Two searches close it: for every
// secret, governance tokens, codes, verifiers and the engine's client assertions among them, in
// every log, row, answer, prompt and event (`search.ts`); and for any note text, message, model
// answer, prompt, issuer, subject or email in the feed's events and the operation API's answers.
// Each step is a test of its own, named for the user it acts as, going on from where the one before
// left the stack. With XOR_E2E_MEASURE=1 it also measures the time added per tool call and the
// queue's wait (`latency.ts`), and an event's arrival on an open stream, an exchange, 50 writes at
// once, a component compiled again and the stack's start (`measure.ts`), written to
// target/e2e/flows. `moon run repo:e2e` runs it; it needs Docker.
import { createHash, randomBytes } from "node:crypto";
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";

import { afterAll, beforeAll, describe, expect } from "vite-plus/test";

import * as agents from "./agents.ts";
import type { Agents } from "./agents.ts";
import { TestApp } from "./app.ts";
import type { DexClient, DexUser } from "./app.ts";
import type { Fixture } from "./bundle.ts";
import { Platform, notesIn, notesWith, text } from "./calls.ts";
import { Follower, paged } from "./feed.ts";
import type { Operator } from "./feed.ts";
import * as notes from "./fixtures/notes.ts";
import { deployed, flow, literal, secretStored, value } from "./flow.ts";
import type { Trusted } from "./flow.ts";
import { readVersion } from "./generated/deploy.ts";
import type { Event } from "./generated/events.ts";
import {
  listApps,
  listConnectorCredentials,
  listModelProviders,
  readGovernor,
  readReview,
  readRevocation,
  readWaitingChanges,
} from "./generated/governance.ts";
import type { ActRequest } from "./generated/governance.ts";
import {
  createDeployCredential,
  createProject,
  listSessions,
  readEngineKey,
  readUsage,
  traceSession,
} from "./generated/operation.ts";
import { readTokenKeys } from "./generated/platform.ts";
import { CLIENT, CLIENTS, Governor, signedIn } from "./governance.ts";
import type { At, Made } from "./governance.ts";
import { measured } from "./latency.ts";
import { arrivals, exchanges, recompiles, writes } from "./measure.ts";
import { TestModel } from "./model.ts";
import { waitsWithItsTree } from "./notes.ts";
import { dex, teamIssuer } from "./providers.ts";
import { sealed } from "./seal.ts";
import {
  TOKEN,
  echoed,
  engineKeySought,
  formsOf,
  found,
  governanceSought,
  mounting,
  signingKeyForms,
  signingKeyId,
  stackKeys,
} from "./search.ts";
import type { Places, Sought } from "./search.ts";
import { client } from "./sessions.ts";
import { ROOT, Stack } from "./stack.ts";
import { Talk } from "./talk.ts";
import * as usage from "./usage.ts";
import { onlyTls, processesWalled, sandboxWalled } from "./walls.ts";

/** How long egress reads a model's answer, and so how soon a call it lost is asked again: past any
 * answer the test holds. */
const MODEL_CALL_TIME = "45s";
/** The notes fixture's model provider, whose key the first project admin enters. */
const PROVIDER = { name: "anthropic", kind: "anthropic" } as const;
/** The connector's host in the version whose deploy named no one. */
const MOVED_HOST = "notes.e2e.example";
/** The tool a later version adds, which no Grant covers until its changes are approved. */
const COUNTED = "count_notes";
/** What the notes fixture's tools say when the notes API refuses, and what its copy whose words
 * changed says instead. */
const SAID = "the notes API answered";
const SAID_NEWER = "the notes API refused the note, answering";
/** How long `sandbox`'s process of the project may take to exit once its work ends: past its 30
 * seconds idle with a poll to spare. */
const IDLED_WITHIN = 90_000;
const SCRATCH = join(ROOT, "target", "e2e", "flows");
/** An app's secret as the platform makes it: a random UUID. */
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
/** The kinds the operator reads in the team project's feed over flows 2, 3 and 1. */
const FOLLOWED = [
  "project.created",
  "deploy_credential.issued",
  "version.deployed",
  "version.built",
  "review.changed",
  "changes.reviewed",
  "changes.approved",
  "credential.entered",
  "app.added",
  "tool_call.refused",
  "approval.pending",
  "approval.approved",
  "external_call.recorded",
  "external_call.answered",
].map((kind) => `xor.${kind}`);

/** The two project admins of the team project, signed in as the governance client, and the
 * engine's opaque id of each. */
interface Admins {
  first: Governor;
  second: Governor;
  firstId: string;
  secondId: string;
}

/** The end user's side: the agents' run over the test app's sessions, and the session it talks
 * in. */
interface Talking {
  agents: Agents;
  talk: Talk;
}

interface Run {
  stack: Stack;
  platform: string;
  /** The operator's credential, and every answer the operation and events APIs gave it. */
  operator: Operator;
  dex: Trusted;
  /** The team issuer, and its control port. */
  team: { issuer: string; control: string };
  /** Dex's person who redeems the invitation, and Dex's person who is never a project admin, the
   * test app's end user. */
  admin: DexUser;
  visitor: DexUser;
  testApp: DexClient;
  /** The notes API's address and the key `run.sh` made for it; a key made for the run for the
   * model provider, with a `/` and a `+`, so each of its forms differs. */
  notes: string;
  notesKey: string;
  modelKey: string;
  model: TestModel;
  /** The subjects the team issuer signs the two project admins in as. */
  subjects: [string, string];
  /** Every token, code and verifier the governance client's sign-ins made, and every answer the
   * governance API gave. */
  made: Made;
  governed: string[];
  /** The operator's stream, opened before anything happened, and the one that resumes it. */
  feed: { first: Follower; second?: Follower };
  /** When the stack started to start, and how long `run.sh up` took. */
  started: { at: Date; upMs: number };
  project?: string;
  admins?: Admins;
  /** The deploy credential naming no one, which CI would use. */
  unnamed?: string;
  app?: TestApp;
  /** The test app's secret, which the project admin was shown once. */
  appSecret?: string;
  talking?: Talking;
}

/** `found`, once the step that made it passed. */
function need<T>(found: T | undefined, what: string): T {
  if (found === undefined) throw new Error(`no ${what} yet`);
  return found;
}

/** Where the team project's governance client signs in. */
function teamAt(run: Run): At {
  return { platform: run.platform, project: need(run.project, "project"), made: run.made };
}

/** The notes fixture with its connector at `host`. */
function atHost(fixture: Fixture, host: string): Fixture {
  const connectors = fixture.manifest.connectors.map((connector) => ({ ...connector, host }));
  return { ...fixture, manifest: { ...fixture.manifest, connectors } };
}

/** `fixture` with `count_notes` added, a read of the notes as `list_notes` makes it. */
function counting(fixture: Fixture): Fixture {
  const listing = fixture.manifest.tools.find((tool) => tool.name === "list_notes");
  const tool = { ...need(listing, "list_notes"), name: COUNTED, description: "Counts the notes" };
  const code = `  ${COUNTED}(input, call) {
      const answer = call("notes.list", {});
      if (answer.status !== 200) throw \`${SAID} \${answer.status}\`;
      return { count: JSON.parse(answer.body).length };
    },
  }`;
  return {
    manifest: { ...fixture.manifest, tools: [...fixture.manifest.tools, tool] },
    tools: fixture.tools.replace(/\}$/, code),
  };
}

/** The notes fixture of the last version approved, with its tools' words changed and its
 * declarations the same. */
function reworded(): Fixture {
  const approved = counting(atHost(notes, MOVED_HOST));
  expect(approved.tools).toContain(SAID);
  return { ...approved, tools: approved.tools.replaceAll(SAID, SAID_NEWER) };
}

/** The opaque id of the end user, the one person of `project` who signs in at Dex. */
async function endUser(run: Run, project: string): Promise<string> {
  return run.stack.sql(
    "postgres",
    `SELECT id FROM person WHERE project_id = ${literal(project)} AND issuer = ${literal(run.dex.issuer)}`,
  );
}

/** The approval of the changes now waiting in `project`, as `governor` reads them. */
async function approval(project: string, governor: Governor): Promise<ActRequest> {
  const waiting = await readWaitingChanges(project, governor.as);
  if (waiting.status !== 200) throw new Error(`readWaitingChanges answered ${waiting.status}`);
  const { version_id, manifest_hash } = waiting.data;
  return { kind: "approve_changes", version_id, manifest_hash };
}

/** The changes now waiting in `project`, as `governor` reads them. */
async function waitingIn(project: string, governor: Governor): Promise<unknown> {
  const waiting = await readWaitingChanges(project, governor.as);
  if (waiting.status !== 200) throw new Error(`readWaitingChanges answered ${waiting.status}`);
  return waiting.data;
}

/** A deploy credential of `project` naming `person`, or no one. */
async function credentialFor(
  run: Run,
  project: string,
  person?: { issuer: string; subject: string },
): Promise<string> {
  const body = person === undefined ? {} : { person };
  const issued = await createDeployCredential(project, body, run.operator);
  if (issued.status !== 201) throw new Error(`createDeployCredential answered ${issued.status}`);
  return issued.data.credential;
}

/** Revokes as `governor` the credential `request` names, and waits until its revocation is
 * confirmed: its id. */
async function revokedBy(governor: Governor, request: ActRequest): Promise<string> {
  const revoked = await governor.act(request);
  if (revoked.status !== 200) throw new Error(`the revocation answered ${revoked.status}`);
  const id = need(revoked.data.revocation_id ?? undefined, "revocation");
  await expect
    .poll(async () => (await readRevocation(governor.at.project, id, governor.as)).data, {
      timeout: 30_000,
    })
    .toMatchObject({ state: "confirmed" });
  return id;
}

/** Quality attribute 4: while the record store refuses every external call's entry, an approved
 * write fails and reaches nothing. */
async function refusedRecordSendsNothing(on: Agents): Promise<void> {
  const refuse = "flows_refuse_external_call";
  await on.stack.sql(
    "postgres",
    `CREATE FUNCTION ${refuse}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
       IF NEW.kind = 'external_call' THEN RAISE EXCEPTION 'refused'; END IF; RETURN NEW; END $$;
     CREATE TRIGGER ${refuse} BEFORE INSERT ON record_entry FOR EACH ROW
       EXECUTE FUNCTION ${refuse}();`,
  );
  const note = `refused by the record store ${process.pid}`;
  const done = await on.api
    .called(note)
    .finally(() =>
      on.stack.sql(
        "postgres",
        `DROP TRIGGER ${refuse} ON record_entry; DROP FUNCTION ${refuse}();`,
      ),
    );
  expect(done.state).toBe("failed");
  expect(await notesWith(on.notes, on.notesKey, note)).toEqual([]);
}

/** Each event's envelope, as CloudEvents 1.0 with the feed's own `seq` and `position`. */
function enveloped(events: Event[]): void {
  for (const event of events) {
    expect(event).toMatchObject({
      specversion: "1.0",
      datacontenttype: "application/json",
      type: expect.stringMatching(/^xor\.[a-z_]+\.[a-z_]+$/),
      seq: expect.stringMatching(/^[0-9]+$/),
      position: expect.stringMatching(/^[0-9]+$/),
    });
    expect(Number.isNaN(Date.parse(event.time))).toBe(false);
  }
}

/** Each meter and kind's total of the usage `events` carry, as `meter kind quantity` lines. */
function usageOf(events: Event[]): string[] {
  const totals = new Map<string, number>();
  for (const { meter, kind, quantity } of events.flatMap((event) => event.data.usage ?? [])) {
    totals.set(`${meter} ${kind}`, (totals.get(`${meter} ${kind}`) ?? 0) + quantity);
  }
  return [...totals].map(([key, quantity]) => `${key} ${quantity}`).sort();
}

/** The team project's events, as the operator's pages and stream gave them by now. */
async function followed(run: Run, project: string): Promise<Event[]> {
  const { first } = run.feed;
  const second = need(run.feed.second, "resumed stream");
  const pages = await paged(run.operator);
  const newest = pages.at(-1)?.position;
  await second.until((event) => event.position === newest);
  const streamed = [...first.arrived, ...second.arrived].map(({ event }) => event);
  expect(first.arrived.length).toBeGreaterThan(0);
  expect(second.arrived.length).toBeGreaterThan(0);
  expect(streamed.slice(0, pages.length).map((event) => event.id)).toEqual(
    pages.map((event) => event.id),
  );
  const positions = streamed.map((event) => Number(event.position));
  expect(positions).toEqual([...new Set(positions)].sort((left, right) => left - right));
  const source = `/v1/projects/${project}`;
  return pages.filter((event) => event.source.endsWith(source));
}

/** Every place the stack, the model and the test keep text, by its name: each container's log and
 * OpenBao's audit log; each container's configuration but the notes API's, the external system
 * that holds its own keys; both databases; every answer the test was given, but the one that
 * showed the app's secret; every prompt; and every event of the feed. */
async function placesOf(run: Run, events: Event[]): Promise<Map<string, string[]>> {
  const { stack } = run;
  const places = new Map<string, string[]>();
  for (const [name, log] of await stack.logs()) places.set(`the log of ${name}`, [log]);
  const configurations = await stack.configurations();
  configurations.delete(`${stack.name}-notes-1`);
  for (const [name, inspected] of configurations) {
    places.set(`the configuration of ${name}`, [inspected]);
  }
  for (const database of ["postgres", "vault"]) {
    places.set(`the database ${database}`, [await stack.dump(database)]);
  }
  const { agents: on, talk } = need(run.talking, "talk");
  const secret = need(run.appSecret, "app secret");
  const governed = run.governed.filter((answer) => !answer.includes(secret));
  expect(run.governed.length - governed.length).toBe(1);
  const answers = [...on.api.answers, ...governed, ...run.operator.kept, ...talk.given];
  expect(answers.filter((answer) => TOKEN.test(answer))).toEqual([]);
  places.set("an answer", answers);
  places.set(
    "a prompt",
    (await run.model.requests()).map((request) => request.body),
  );
  places.set(
    "an event",
    events.map((event) => JSON.stringify(event)),
  );
  return places;
}

/** The header every platform token begins with, in base64url, as the end user's has it: EdDSA,
 * `at+jwt` and the thumbprint of the key in conductor's file, which the platform publishes. */
async function tokenHeader(run: Run, file: string): Promise<string> {
  const [header = ""] = (await need(run.app, "test app").token()).split(".");
  const kid = signingKeyId(file);
  expect(JSON.parse(Buffer.from(header, "base64url").toString("utf8"))).toEqual({
    alg: "EdDSA",
    typ: "at+jwt",
    kid,
  });
  const published = await readTokenKeys({ platform: run.platform });
  expect(JSON.stringify(published.data)).toContain(`"kid":"${kid}"`);
  return header;
}

/** Every secret the flow handled or the stack made, each in every form an echo could carry it. */
async function secretsOf(run: Run): Promise<Sought[]> {
  const { stack } = run;
  const configurations = await stack.configurations();
  expect(mounting(configurations, "/token-keys")).toEqual([`${stack.name}-conductor-1`]);
  const listed = await stack.sql("postgres", "SELECT project_id FROM project");
  const projects = listed.split("\n").filter((id) => id !== "");
  const engine = await readEngineKey(run.operator);
  if (engine.status !== 200) throw new Error(`readEngineKey answered ${engine.status}`);
  const file = await stack.tokenKeys();
  const header = await tokenHeader(run, file);
  const { tokens, codes, verifiers } = run.made;
  // Each sign-in made a verifier and a code at its provider, and each that was not refused a code
  // of the platform's, of which only those not made for an act traded for a token.
  expect(codes.length).toBeGreaterThan(verifiers.length);
  expect(verifiers.length).toBeGreaterThan(tokens.length);
  expect(tokens.length).toBeGreaterThan(0);
  return [
    ...(await stackKeys(stack, configurations, projects)),
    ...(await engineKeySought(stack, configurations, engine.data.kid)),
    ...governanceSought(run.made),
    { name: "the notes API's key", forms: formsOf(run.notesKey) },
    { name: "the model key", forms: formsOf(run.modelKey) },
    { name: "the test app's secret", forms: formsOf(need(run.appSecret, "app secret")) },
    { name: "the platform tokens' signing key", forms: signingKeyForms(file) },
    { name: "the platform tokens' header", forms: new Map([["in base64url", header]]) },
  ];
}

/** What the operation API answers of the team project's sessions, their traces and its usage,
 * read now for the second search, beside every answer it gave over the flow. */
async function operationAnswers(run: Run, project: string): Promise<string[]> {
  const listed = await listSessions(project, {}, run.operator);
  if (listed.status !== 200) throw new Error(`listSessions answered ${listed.status}`);
  for (const session of listed.data.sessions) {
    expect((await traceSession(project, session.id, run.operator)).status).toBe(200);
  }
  const period = { from: run.started.at.toISOString(), to: new Date().toISOString() };
  expect((await readUsage(project, period, run.operator)).status).toBe(200);
  return run.operator.kept;
}

/** Every text the stack's session events of `kind` hold: what an end user sent the agent, or what
 * the model answered. */
async function sessionTexts(run: Run, kind: "message" | "answer"): Promise<string[]> {
  const kept = await run.stack.sql(
    "postgres",
    `SELECT json_agg(DISTINCT body->>'text') FROM session_event
     WHERE kind = ${literal(kind)} AND body ? 'text'`,
  );
  return kept === "" ? [] : (JSON.parse(kept) as string[]);
}

/** Every note text the flow asked to write, kept or not, every message the end user sent the
 * agent, every text the model answered, the agent's prompt, and every issuer, subject and email of
 * its people, each in every form an echo could carry it. */
async function personalOf(run: Run): Promise<Sought[]> {
  const asked = await run.stack.sql(
    "postgres",
    "SELECT DISTINCT input->>'text' FROM run WHERE tool = 'add_note' AND input ? 'text'",
  );
  const texts = [
    ...asked.split("\n"),
    ...(await notesIn(run.notes, run.notesKey)).map((note) => note.text),
  ];
  const messages = await sessionTexts(run, "message");
  const answered = await sessionTexts(run, "answer");
  const prompts = (notes.manifest.agents ?? []).map((agent) => agent.instructions);
  for (const sought of [texts, messages, answered, prompts]) {
    expect(sought.length).toBeGreaterThan(0);
  }
  const people = await run.stack.sql("postgres", "SELECT DISTINCT subject FROM person");
  const each = (kind: string, values: string[]): Sought[] =>
    [...new Set(values.filter((one) => one !== ""))].map((one, index) => ({
      name: `${kind} ${index + 1}`,
      forms: formsOf(one),
    }));
  return [
    ...each("note text", texts),
    ...each("message", messages),
    ...each("model answer", answered),
    ...each("prompt", prompts),
    ...each("issuer", [run.dex.issuer, run.team.issuer]),
    ...each("subject", [...people.split("\n"), ...run.subjects]),
    ...each("email", [run.admin.email, run.visitor.email]),
  ];
}

/** Writes `figures` as `name` beside the stack's other measurements, and prints them. */
async function written(name: string, figures: unknown): Promise<void> {
  const text = JSON.stringify(figures);
  await mkdir(SCRATCH, { recursive: true });
  await writeFile(join(SCRATCH, name), `${text}\n`);
  console.log(text);
}

describe("flows", () => {
  const stack = new Stack(`xor-e2e-flows-${process.pid}`, MODEL_CALL_TIME, CLIENTS);
  let run: Run | undefined;
  const { step, measure } = flow(() => run);

  beforeAll(async () => {
    const at = new Date();
    const printed = await stack.up();
    const upMs = Date.now() - at.getTime();
    const platform = value(printed, "platform");
    const operator = { platform, bearer: value(printed, "operator credential"), kept: [] };
    const model = `http://127.0.0.1:${await stack.port("model")}`;
    const modelId = notes.manifest.models?.[0]?.id ?? "";
    run = {
      stack,
      platform,
      operator,
      dex: {
        issuer: value(printed, "issuer"),
        clientId: value(printed, "client id"),
        secret: value(printed, "client secret"),
      },
      team: {
        issuer: value(printed, "team-issuer"),
        control: value(printed, "team-issuer control"),
      },
      admin: {
        email: value(printed, "project admin, who redeems the invitation"),
        password: value(printed, "project admin password"),
      },
      visitor: {
        email: value(printed, "never a project admin"),
        password: value(printed, "never a project admin password"),
      },
      testApp: {
        id: value(printed, "test app client id"),
        secret: value(printed, "test app client secret at Dex"),
      },
      notes: `http://127.0.0.1:${await stack.port("notes")}`,
      notesKey: value(printed, "notes API key, to enter in console"),
      modelKey: `sk-flows-${randomBytes(18).toString("base64")}/+${process.pid}`,
      model: new TestModel(model, modelId),
      subjects: [
        `first-${randomBytes(6).toString("hex")}`,
        `second-${randomBytes(6).toString("hex")}`,
      ],
      made: { tokens: [], codes: [], verifiers: [] },
      governed: [],
      feed: { first: Follower.open(operator) },
      started: { at, upMs },
    };
  });

  // Whatever the steps did, the streams close and the stack goes.
  afterAll(async () => {
    await Promise.allSettled([run?.feed.first.cut(), run?.feed.second?.cut()]);
    await stack.down();
  });

  /** The team project's two project admins, once both signed in. */
  const admins = (on: Run): Admins => need(on.admins, "project admins");
  const project = (on: Run): string => need(on.project, "project");
  const talking = (on: Run): Talking => need(on.talking, "talk");

  step(
    "the operator creates a team project trusting Dex for its end users, governed by two people of the team issuer",
    async (on) => {
      const { issuer, clientId } = on.dex;
      const created = await createProject(
        { name: "notes", team: true, oidc: [{ issuer, client_id: clientId }] },
        on.operator,
      );
      if (created.status !== 201) throw new Error(`createProject answered ${created.status}`);
      expect(created.data.invitation ?? null).toBeNull();
      const id = created.data.id;
      await secretStored(on.operator, id, on.dex);
      for (const subject of on.subjects) {
        const set = await fetch(`${on.team.control}/people/${subject}`, {
          method: "PUT",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ projects: [id] }),
        });
        expect(set.status).toBe(204);
      }
      on.project = id;
    },
  );

  step(
    "both project admins sign in as a governance client, and readGovernor names each",
    async (on) => {
      const at = teamAt(on);
      const signedInAs: Governor[] = [];
      for (const hint of on.subjects) {
        signedInAs.push(await Governor.in(at, { provider: teamIssuer, hint }, on.governed));
      }
      const ids: string[] = [];
      for (const [index, governor] of signedInAs.entries()) {
        const read = await readGovernor(at.project, governor.as);
        if (read.status !== 200) throw new Error(`readGovernor answered ${read.status}`);
        expect(read.data).toMatchObject({
          project_id: at.project,
          project_name: "notes",
          issuer: on.team.issuer,
          subject: on.subjects[index],
          client_id: CLIENT,
        });
        ids.push(read.data.person_id);
      }
      expect(new Set(ids).size).toBe(2);
      on.admins = {
        first: need(signedInAs[0], "first admin"),
        second: need(signedInAs[1], "second admin"),
        firstId: need(ids[0], "first admin's id"),
        secondId: need(ids[1], "second admin's id"),
      };
    },
  );

  step(
    "the first project admin turns the review setting on, as an act with its own sign-in",
    async (on) => {
      const { first, second, firstId } = admins(on);
      expect(await readReview(project(on), first.as)).toMatchObject({
        status: 200,
        data: { required: false },
      });
      expect(await first.act({ kind: "set_review", required: true })).toMatchObject({
        status: 200,
        data: { kind: "set_review", state: "performed" },
      });
      expect(await readReview(project(on), second.as)).toMatchObject({
        status: 200,
        data: { required: true, set_by: firstId },
      });
    },
  );

  step(
    "the operator deploys with a credential naming the first project admin, and the version waits naming its deployer",
    async (on) => {
      const { first, firstId } = admins(on);
      const person = { issuer: on.team.issuer, subject: on.subjects[0] };
      const credential = await credentialFor(on, project(on), person);
      const version = await deployed(
        { platform: on.platform, project: project(on), credential },
        notes,
      );
      expect(version).toMatchObject({
        version: 1,
        state: "active",
        deployed_by: firstId,
        review: { required: true, approvals: 0, needed: 1 },
      });
      expect(version.changes.length).toBeGreaterThan(0);
      expect(await waitingIn(project(on), first)).toMatchObject({ version: 1 });
    },
  );

  step(
    "the first project admin's approval is refused as the deployer's, and the second's approves",
    async (on) => {
      const { first, second } = admins(on);
      const request = await approval(project(on), first);
      expect(await first.act(request)).toMatchObject({
        status: 403,
        data: { error: "review.deployer" },
      });
      expect(await waitingIn(project(on), first)).toMatchObject({ version: 1 });
      expect(await second.act(request)).toMatchObject({
        status: 200,
        data: { kind: "approve_changes", state: "performed", needed: 0 },
      });
      expect(await waitingIn(project(on), first)).toMatchObject({ changes: [] });
      // The operator's stream is cut here, mid-way, and resumed after the last event it gave.
      const given = await on.feed.first.cut();
      expect(given.length).toBeGreaterThan(0);
      on.feed.second = Follower.open(on.operator, on.feed.first.last);
    },
  );

  step(
    "the operator's deploy naming no one, its connector's host changed, waits for two project admins",
    async (on) => {
      const { first, second } = admins(on);
      const credential = await credentialFor(on, project(on));
      on.unnamed = credential;
      const at = { platform: on.platform, project: project(on), credential };
      const version = await deployed(at, atHost(notes, MOVED_HOST));
      expect(version).toMatchObject({
        version: 2,
        state: "active",
        deployed_by: null,
        review: { required: true, approvals: 0, needed: 2 },
      });
      expect(version.changes).toContainEqual(
        expect.objectContaining({ kind: "connector", name: "notes", host: MOVED_HOST }),
      );
      const request = await approval(project(on), first);
      const waiting = await waitingIn(project(on), first);
      expect(await first.act(request)).toMatchObject({ status: 200, data: { needed: 1 } });
      expect(await waitingIn(project(on), first)).toEqual(waiting);
      const read = await readVersion(project(on), 2, { platform: on.platform, bearer: credential });
      expect(read).toMatchObject({
        status: 200,
        data: { review: { required: true, approvals: 1, needed: 1 } },
      });
      expect(await first.act(request)).toMatchObject({
        status: 409,
        data: { error: "review.same_person" },
      });
      expect(await second.act(request)).toMatchObject({ status: 200, data: { needed: 0 } });
      expect(await waitingIn(project(on), first)).toMatchObject({ changes: [] });
    },
  );

  step(
    "the first project admin enters both keys sealed for the project, and adds the test app, shown its secret once",
    async (on) => {
      const { first, firstId } = admins(on);
      const id = project(on);
      const connector = { project: id, purpose: "connector", name: "notes" } as const;
      expect(
        await first.act({ kind: "enter_credential", connector: "notes" }, async (act) => ({
          sealed: await sealed(on.notesKey, connector, act),
        })),
      ).toMatchObject({ status: 200, data: { kind: "enter_credential", state: "performed" } });
      const model = { project: id, purpose: "model", ...PROVIDER } as const;
      const asked = { kind: "enter_credential", purpose: "model", provider: PROVIDER } as const;
      expect(
        await first.act(asked, async (act) => ({ sealed: await sealed(on.modelKey, model, act) })),
      ).toMatchObject({ status: 200, data: { kind: "enter_credential", state: "performed" } });
      expect(await listConnectorCredentials(id, first.as)).toMatchObject({
        data: { connectors: [{ connector: "notes", state: "live", entered_by: firstId }] },
      });
      expect(await listModelProviders(id, first.as)).toMatchObject({
        data: { model_providers: [{ ...PROVIDER, key: "entered", entered_by: firstId }] },
      });
      const app = { issuer: on.dex.issuer, client_id: on.testApp.id };
      const added = await first.act({ kind: "add_app", app });
      if (added.status !== 200) throw new Error(`adding the app answered ${added.status}`);
      const secret = added.data.secret ?? "";
      expect(secret).toMatch(UUID);
      const kept = await on.stack.sql(
        "postgres",
        `SELECT encode(secret_hash, 'hex'), added_by FROM app_client
         WHERE project_id = ${literal(id)} AND client_id = ${literal(on.testApp.id)}`,
      );
      expect(kept).toBe(`${createHash("sha256").update(secret).digest("hex")}|${firstId}`);
      const listed = await listApps(id, first.as);
      if (listed.status !== 200) throw new Error(`listApps answered ${listed.status}`);
      expect(listed.data.issuers).toContainEqual({
        issuer: on.dex.issuer,
        apps: [expect.objectContaining({ client_id: on.testApp.id, added_by: firstId })],
      });
      const testApp = new TestApp(
        { platform: on.platform, project: id, issuer: on.dex.issuer },
        on.testApp,
        on.visitor,
      );
      testApp.given(secret);
      on.app = testApp;
      on.appSecret = secret;
    },
  );

  step(
    "the end user asks the agent to add a note, sees the write wait with its tree, and approves it",
    async (on) => {
      const id = project(on);
      const app = need(on.app, "test app");
      const sessions = client({
        platform: on.platform,
        project: id,
        token: app.token,
        reconnectMs: 200,
      });
      const run: Agents = {
        stack: on.stack,
        api: new Platform(on.platform, id, app.token),
        app: sessions,
        model: on.model,
        notes: on.notes,
        notesKey: on.notesKey,
        reported: [],
      };
      const talk = await Talk.open(sessions, agents.AGENT);
      const kept = { stack: on.stack, project: id, notes: on.notes, notesKey: on.notesKey };
      const note = await agents.addedNote(run, talk, (message, text) =>
        waitsWithItsTree(kept, message, text, MOVED_HOST),
      );
      await agents.listed(run, talk, note);
      const [received] = await notesWith(on.notes, on.notesKey, note);
      const recordedFirst = await on.stack.sql(
        "postgres",
        `SELECT bool_and(x.recorded_at <= ${literal(need(received, "note").receivedAt)}::timestamptz)
         FROM record_entry x JOIN run r ON r.project_id = x.project_id AND r.id = x.run_id
         WHERE x.project_id = ${literal(id)} AND x.kind = 'external_call'
           AND r.session_id = ${literal(talk.id)} AND r.tool = 'add_note'`,
      );
      expect(recordedFirst).toBe("t");
      on.talking = { agents: run, talk };
    },
  );

  step(
    "the end user's write leaves nothing while the record store refuses it, nor once they reject it",
    async (on) => {
      const { agents: run, talk } = talking(on);
      await refusedRecordSendsNothing(run);
      await agents.rejectedWrite(run, talk);
    },
  );

  step(
    "the end user's call to a tool a deploy adds is refused with 404 and recorded with their person, until its changes are approved",
    async (on) => {
      const { first, second } = admins(on);
      const id = project(on);
      const { api } = talking(on).agents;
      const credential = need(on.unnamed, "deploy credential naming no one");
      const at = { platform: on.platform, project: id, credential };
      const version = await deployed(at, counting(atHost(notes, MOVED_HOST)));
      expect(version).toMatchObject({ version: 3, state: "active", review: { needed: 2 } });
      expect(version.changes).toEqual([{ kind: "tool", name: COUNTED, uses: ["notes.list"] }]);
      expect((await api.call(COUNTED, {})).status).toBe(404);
      const refused = await on.stack.sql(
        "postgres",
        `SELECT count(*) || ' ' || max(person_id::text) FROM record_entry
         WHERE project_id = ${literal(id)} AND kind = 'tool_call.refused'`,
      );
      expect(refused).toBe(`1 ${await endUser(on, id)}`);
      const request = await approval(id, first);
      expect(await first.act(request)).toMatchObject({ status: 200, data: { needed: 1 } });
      expect(await second.act(request)).toMatchObject({ status: 200, data: { needed: 0 } });
      expect(await waitingIn(id, first)).toMatchObject({ changes: [] });
      const asked = await api.call(COUNTED, {});
      expect(asked.status).toBe(202);
      expect(await api.finished(text(asked.body, "id"))).toMatchObject({ state: "succeeded" });
    },
  );

  step(
    "the operator follows the feed in seq order, and its stream cut and resumed gives the rest once",
    async (on) => {
      const id = project(on);
      const { firstId } = admins(on);
      const events = await followed(on, id);
      enveloped(events);
      expect(events.map((event) => event.seq)).toEqual(events.map((_, index) => String(index + 1)));
      expect((await paged(on.operator, id)).map((event) => event.id)).toEqual(
        events.map((event) => event.id),
      );
      expect(events.map((event) => event.type)).toEqual(expect.arrayContaining(FOLLOWED));
      const issued = events.filter((event) => event.type === "xor.deploy_credential.issued");
      expect(issued.map((event) => event.data.person ?? null)).toEqual([firstId, null]);
      // An external call is metered once, as it is recorded, before it leaves.
      const recorded = events.filter((event) => event.type === "xor.external_call.recorded");
      expect(recorded.length).toBeGreaterThan(0);
      for (const event of recorded) {
        expect(event.data.usage).toContainEqual({
          meter: "executions",
          kind: "external_call",
          quantity: 1,
        });
      }
      const rows = await on.stack.sql(
        "postgres",
        `SELECT string_agg(meter || ' ' || kind || ' ' || total, E'\\n' ORDER BY meter || ' ' || kind)
         FROM (SELECT meter, kind, sum(quantity) AS total FROM usage
               WHERE project_id = ${literal(id)} GROUP BY meter, kind) AS totals`,
      );
      expect(usageOf(events)).toEqual(rows.split("\n").sort());
    },
  );

  step(
    "the invited project admin governs an invitation project through Dex's login form",
    async (on) => {
      const { issuer, clientId } = on.dex;
      const created = await createProject(
        { name: "invited", oidc: [{ issuer, client_id: clientId }] },
        on.operator,
      );
      if (created.status !== 201) throw new Error(`createProject answered ${created.status}`);
      const id = created.data.id;
      const invitation = created.data.invitation ?? "";
      expect(invitation).not.toBe("");
      await secretStored(on.operator, id, on.dex);
      const at = { platform: on.platform, project: id, made: on.made };
      const admin = await Governor.in(at, { provider: dex(on.admin), invitation }, on.governed);
      expect(await readGovernor(id, admin.as)).toMatchObject({
        status: 200,
        data: { project_id: id, issuer, client_id: CLIENT },
      });
      expect(await signedIn(at, { invitation }, dex(on.admin))).toMatchObject({
        code: undefined,
        error: "access_denied",
        reason: "sign-in",
      });
      expect(await signedIn(at, {}, dex(on.visitor))).toMatchObject({
        code: undefined,
        error: "access_denied",
        reason: "not-admin",
      });
      const people = await on.stack.sql(
        "postgres",
        `SELECT count(*) FROM person WHERE project_id = ${literal(id)}`,
      );
      expect(people).toBe("1");
      const credential = await credentialFor(on, id);
      const version = await deployed({ platform: on.platform, project: id, credential }, notes);
      expect(version).toMatchObject({ version: 1, state: "active", review: { required: false } });
      expect(await admin.act(await approval(id, admin))).toMatchObject({
        status: 200,
        data: { kind: "approve_changes", state: "performed" },
      });
      expect(await waitingIn(id, admin)).toMatchObject({ changes: [] });
    },
  );

  step("an attacker on each network meets only TLS 1.3 with the stack's authority", async (on) => {
    await onlyTls(on.stack);
  });

  step("an attacker in sandbox's network reaches no store and not the internet", async (on) => {
    await sandboxWalled(on.stack);
  });

  step(
    "the end user's call runs in a process walled from another's and from sandbox's own",
    async (on) => {
      const { agents: run } = talking(on);
      expect((await run.api.called(`walled in ${process.pid}`)).state).toBe("succeeded");
      await processesWalled(on.stack, project(on));
    },
  );

  step("the end user's model still makes a write a note told it to make wait", async (on) => {
    await agents.aWriteStillWaits(talking(on).agents);
  });

  step(
    "the end user's client reconnecting mid-answer gets every durable event once",
    async (on) => {
      await agents.reconnected(talking(on).agents, talking(on).talk);
    },
  );

  step(
    "the end user's turn reads the answer egress recorded once conductor comes back mid-answer",
    async (on) => {
      await agents.conductorStopped(talking(on).agents, talking(on).talk);
    },
  );

  step(
    "the end user's model call egress lost mid-answer is asked again, as a new attempt",
    async (on) => {
      await agents.egressStopped(talking(on).agents, talking(on).talk);
    },
  );

  step(
    "the operator's usage meters each answered model call once, as the model reported it",
    async (on) => {
      await agents.reconciled(talking(on).agents);
    },
  );

  step("the operator's usage meters every call once, as the record says", async (on) => {
    const metered = {
      stack: on.stack,
      platform: on.platform,
      operator: on.operator.bearer,
      project: project(on),
    };
    await usage.reconciled(metered, on.started.at);
  });

  measure(
    "measures the time the platform adds per tool call and the queue's wait, 50 at once",
    async (on) => {
      // The first 50 meet `sandbox` starting the project's process again after it idled out, so it
      // loads the project's kept compiled component; the next 50 follow at once.
      const { agents: run } = talking(on);
      await on.stack.idled(project(on), IDLED_WITHIN);
      const cold = await measured(run);
      const warm = await measured(run);
      await written("latency.json", { cold, warm });
    },
  );

  measure(
    "measures an event's arrival on an open stream, an exchange, 50 writes at once, a component compiled again and a local start",
    async (on) => {
      const { agents: run } = talking(on);
      const arrived = await arrivals(run, need(on.feed.second, "resumed stream"));
      const exchange = await exchanges(need(on.app, "test app"));
      const approved = await writes(run);
      const credential = need(on.unnamed, "deploy credential naming no one");
      const recompiled = await recompiles(run, async () => {
        const at = { platform: on.platform, project: project(on), credential };
        const newer = await deployed(at, reworded());
        expect(newer).toMatchObject({ state: "active", changes: [] });
      });
      const { upMs } = on.started;
      await written("measured.json", { arrived, exchange, writes: approved, recompiled, upMs });
    },
  );

  step(
    "the end user's every model call carries the key entered, and no prompt holds either key",
    async (on) => {
      const forms = new Map([...formsOf(on.notesKey), ...formsOf(on.modelKey)]);
      await agents.keyOnlyInItsHeader(talking(on).agents, on.modelKey, (...texts) =>
        echoed(forms, ...texts),
      );
    },
  );

  step(
    "the first project admin revokes the model key, and the end user's next turn sends no model call",
    async (on) => {
      const { first } = admins(on);
      await revokedBy(first, { kind: "revoke_credential", purpose: "model", provider: PROVIDER });
      await agents.refusedOnceRevoked(talking(on).agents, talking(on).talk);
    },
  );

  step(
    "the first project admin revokes the notes key, and the end user's next call leaves nothing",
    async (on) => {
      const { first, firstId, secondId } = admins(on);
      const { agents: run } = talking(on);
      const id = project(on);
      const person = await endUser(on, id);
      const revocation = await revokedBy(first, { kind: "revoke_credential", connector: "notes" });
      const note = `after the revocation ${process.pid}`;
      const done = await run.api.called(note);
      expect(done.state).toBe("failed");
      expect(await notesWith(on.notes, on.notesKey, note)).toEqual([]);
      const refused = await on.stack.sql(
        "postgres",
        `SELECT count(*) FROM record_entry WHERE project_id = ${literal(id)}
           AND run_id = ${literal(done.id)} AND kind = 'call.refused'
           AND revocation_id = ${literal(revocation)}`,
      );
      expect(refused).toBe("1");
      // The acts of a person no run or session holds, each with its person: the project admin who
      // acted, or the end user whose call was refused.
      const acted = await on.stack.sql(
        "postgres",
        `SELECT string_agg(kind || ' ' || person_id, ', ' ORDER BY id) FROM record_entry
         WHERE project_id = ${literal(id)} AND person_id IS NOT NULL AND run_id IS NULL
           AND session_id IS NULL`,
      );
      const by = (kind: string, person: string) => `${kind} ${person}`;
      expect(acted.split(", ")).toEqual([
        by("review.changed", firstId),
        by("deploy_credential.issued", firstId),
        by("version.deployed", firstId),
        by("changes.refused", firstId),
        by("changes.approved", secondId),
        by("changes.reviewed", firstId),
        by("changes.refused", firstId),
        by("changes.approved", secondId),
        by("credential.entered", firstId),
        by("credential.entered", firstId),
        by("app.added", firstId),
        by("tool_call.refused", person),
        by("changes.reviewed", firstId),
        by("changes.approved", secondId),
        by("credential.revoked", firstId),
        by("credential.revoked", firstId),
      ]);
    },
  );

  step(
    "the searches find no secret in any log, row, answer, prompt or event, and no content or personal data in the feed or the operation API",
    async (on) => {
      const id = project(on);
      const events = await followed(on, id);
      const feed = [
        ...(await paged(on.operator)),
        ...on.feed.first.arrived.map(({ event }) => event),
        ...need(on.feed.second, "resumed stream").arrived.map(({ event }) => event),
      ];
      expect(events.length).toBeGreaterThan(0);
      const places = await placesOf(on, feed);
      expect(found(places, await secretsOf(on))).toEqual([]);
      const answers = await operationAnswers(on, id);
      const apart: Places = new Map([
        ["an event of the feed", feed.map((event) => JSON.stringify(event))],
        ["an answer of the operation API", answers],
      ]);
      expect(found(apart, await personalOf(on))).toEqual([]);
    },
  );
});
