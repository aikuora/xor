// A project admin governs a deployed project in console, and its end user acts through the notes
// app, end to end on one machine: the local stack under a Compose project of the test's own, with
// a short console session and a short time for egress to read a model's answer; `xor` signs in,
// creates a project trusting the stack's Dex and deploys `examples/notes`, which says its model
// provider needs a key, and whose runs load the component its build kept; then Chromium, through
// Dex for each sign-in, redeems the invitation, adds the test app on the Apps page, approves the
// version's changes, enters the notes API's key sealed in the browser, while the platform API makes
// the calls, each write recorded before the notes API receives it, and none sent while the record
// store refuses to record it. From where an attacker stands, on each internal network and in
// `sandbox`'s container, it then finds every unit and store on TLS 1.3 with the installation's
// authority alone, `sandbox`'s network reaching no store, and a project's process walled from
// another's and from `sandbox`'s main process (`walls.ts`). The project admin enters the model
// provider's key the same way, and an app
// talks to the agent through the platform API's sessions, at the test model provider (`agents.ts`,
// with the other helpers that need no browser, in the engine's end-to-end package). The
// project admin then adds the notes app on the Apps page, and the test gives it the secret the
// page showed once, through `run.sh app-secret`; in Chromium, the end user signs in to the app
// through Dex, asks the agent for a note, sees the write's exact effect in the chat, and approves
// it, then rejects a second one (`notes.ts`). The test reconciles the usage the operation API
// answers with the record (`usage.ts`) before the model key is revoked; then the notes API's key
// is revoked, the admin signs out, and signs in again after signing out and after the session
// expired. It fails on any content-security-policy violation in console or in the app, and, after
// the flow, searches every log, every container's configuration, both databases, every answer,
// event, step and prompt (`search.ts`) for both keys it entered, raw and in each encoding an echo
// could carry them in, for both apps' secrets, for the key platform tokens are signed with, for
// every key the stack made, and for the header every platform token begins with: the notes API's key is the only one it accepts,
// and vault's configuration holds none, so a call that carried it used the sealed one. Each step is
// a test of its own, named for what it shows, and goes on from where the one before left the
// stack. With XOR_E2E_MEASURE=1 it also measures the time the platform adds per tool call with 50
// calls at once (`latency.ts`); the time of a token exchange, the time the platform adds to 50
// writes the app asks for at once, approved, cold and warm, the time a component takes to compile
// again when two versions' runs alternate, and the stack's start (`measure.ts`); it prints them
// and writes them to target/e2e/console/latency.json and measured.json.
// The test also asks for tool calls, approvals and sessions as the test app's end user, with the
// platform token the test app trades that person's ID token from Dex for (`app.ts`).
// `moon run repo:e2e` runs it; it needs Docker, Chromium and the system's keychain.
import { createHash, randomBytes } from "node:crypto";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";

import { chromium } from "playwright";
import type { Browser, Page } from "playwright";
import { afterAll, beforeAll, describe, expect, it } from "vite-plus/test";

import { standard } from "../../../../examples/notes/xor/models/standard.ts";
import * as agents from "../../../../services/conductor/tests/e2e/agents.ts";
import type { Agents } from "../../../../services/conductor/tests/e2e/agents.ts";
import { TestApp } from "../../../../services/conductor/tests/e2e/app.ts";
import { POLICY, SESSION_COOKIE, TOKEN, Watch, atDex, readable } from "./browser.ts";
import type { DexUser, Person } from "./browser.ts";
import { Platform, notesWith, text } from "../../../../services/conductor/tests/e2e/calls.ts";
import { measured } from "../../../../services/conductor/tests/e2e/latency.ts";
import { exchanges, recompiles, writes } from "../../../../services/conductor/tests/e2e/measure.ts";
import { TestModel } from "../../../../services/conductor/tests/e2e/model.ts";
import * as notesApp from "./notes.ts";
import type { NotesApp } from "./notes.ts";
import {
  echoed,
  formsOf,
  found,
  mounting,
  signingKeyForms,
  signingKeyId,
  stackKeys,
} from "../../../../services/conductor/tests/e2e/search.ts";
import type { Sought } from "../../../../services/conductor/tests/e2e/search.ts";
import { client } from "../../../../services/conductor/tests/e2e/sessions.ts";
import { ROOT, Stack } from "../../../../services/conductor/tests/e2e/stack.ts";
import type { Printed } from "../../../../services/conductor/tests/e2e/stack.ts";
import { Talk } from "../../../../services/conductor/tests/e2e/talk.ts";
import * as usage from "../../../../services/conductor/tests/e2e/usage.ts";
import {
  onlyTls,
  processesWalled,
  sandboxWalled,
} from "../../../../services/conductor/tests/e2e/walls.ts";
import { Xor, changedDeployed } from "./xor.ts";

/** How long the stack's console sessions last: past the flow from the invitation to signing out. */
const LIFETIME_SECONDS = 60;
/** How long egress reads a model's answer, and so how soon a call it lost is asked again: past any
 * answer the test holds. */
const MODEL_CALL_TIME = "45s";
/** The example's model provider, whose key the project admin enters. */
const PROVIDER = "anthropic";
/** How long a page may take to reach a state, a round trip through Dex included. */
const STEP_MS = 30_000;
/** How long `sandbox`'s process of the project may take to exit once its work ends: past its 30
 * seconds idle with a poll to spare. */
const IDLED_WITHIN = 90_000;
const EXAMPLE = join(ROOT, "examples", "notes", "xor");
const SCRATCH = join(ROOT, "target", "e2e", "console");
/** An app's secret as the platform makes it: a random UUID. */
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
/** What the end user asks the agent to note in the notes app, and then to note but rejects. */
const APPROVED_NOTE = "hello";
const REJECTED_NOTE = "goodbye";

interface Run {
  stack: Stack;
  printed: Printed;
  xor: Xor;
  browser: Browser;
  watch: Watch;
  /** The test app's server, which holds its end user's platform tokens. */
  app: TestApp;
  api: Platform;
  /** The project's console address, `<platform>/console/<project id>/`. */
  console: string;
  invitation: string;
  notes: string;
  key: string;
  /** A key for the model provider, made for the run with a `/` and a `+`, so each form differs. */
  modelKey: string;
  model: TestModel;
  admin: DexUser;
  visitor: DexUser;
  /** The notes app's address and its client id at Dex. */
  notesApp: { address: string; clientId: string };
  /** The secret console showed for each app added, by its client id. */
  secrets: Map<string, string>;
  operator: string;
  /** When the stack started to start, and how long `run.sh up` took to start it, and
   * `run.sh app-secret` the notes app. */
  started: { at: Date; upMs: number; appMs?: number };
}

/** The people of the flow, each in a Chromium context of their own: the project admin, a person
 * Dex knows who is no project admin, and the notes app's end user. */
interface People {
  admin: Person;
  other: Person;
  endUser: Person;
}

function value(printed: Printed, label: string): string {
  const found = printed.get(label);
  if (found === undefined) throw new Error(`run.sh up printed no ${label}`);
  return found;
}

/** The stack, `xor` signed in, the project created and deployed. */
async function deployed(
  stack: Stack,
  printed: Printed,
  xor: Xor,
): Promise<Omit<Run, "browser" | "started">> {
  const platform = xor.platform;
  const notesApp = {
    address: value(printed, "notes app, once run.sh app-secret gave it its secret"),
    clientId: value(printed, "notes app client id at Dex, to add in console"),
  };
  const client = { id: value(printed, "client id"), secret: value(printed, "client secret") };
  const project = await xor.createProject("notes", value(printed, "issuer"), client);
  const first = await xor.deploy(EXAMPLE, project.id);
  expect(first).toContain("Version 1 runs.");
  expect(first).toContain("wait for a project admin:");
  expect(first).toContain(`+ provider ${PROVIDER}, kind anthropic (needs a key)`);
  const control = `http://127.0.0.1:${await stack.port("model")}`;
  const app = new TestApp(
    { platform, project: project.id, issuer: value(printed, "issuer") },
    {
      id: value(printed, "test app client id"),
      secret: value(printed, "test app client secret at Dex"),
    },
    {
      email: value(printed, "never a project admin"),
      password: value(printed, "never a project admin password"),
    },
  );
  return {
    stack,
    printed,
    xor,
    watch: new Watch(platform, notesApp.address),
    app,
    api: new Platform(platform, project.id, app.token),
    console: `${platform}/console/${project.id}/`,
    invitation: project.invitation,
    notes: `http://127.0.0.1:${await stack.port("notes")}`,
    key: value(printed, "notes API key, to enter in console"),
    modelKey: `sk-e2e-${randomBytes(18).toString("base64")}/+${process.pid}`,
    model: new TestModel(control, standard.id),
    admin: {
      email: value(printed, "project admin, who redeems the invitation"),
      password: value(printed, "project admin password"),
    },
    visitor: {
      email: value(printed, "never a project admin"),
      password: value(printed, "never a project admin password"),
    },
    notesApp,
    secrets: new Map(),
    operator: value(printed, "operator credential"),
  };
}

/** Starts a sign-in at the project's one provider from the page it is on, through Dex as `user`. */
async function signIn(page: Page, user: DexUser): Promise<void> {
  await page.getByRole("button", { name: /^Sign in at / }).click();
  await atDex(page, user);
}

/** The project admin's console, once its session's data arrived. */
async function inConsole(run: Run, page: Page): Promise<void> {
  await page.waitForURL(run.console, { timeout: STEP_MS });
  await expect
    .poll(() => page.getByRole("button", { name: "You, project admin" }).count(), {
      timeout: STEP_MS,
    })
    .toBe(1);
}

/** The browser holds one cookie of the platform, its HttpOnly session, and no token anywhere. */
async function onlyTheSession(run: Run, { context, page }: Person): Promise<string> {
  const cookies = await context.cookies(run.api.address);
  expect(cookies.map((cookie) => cookie.name)).toEqual([SESSION_COOKIE]);
  const [session] = cookies;
  expect(session?.httpOnly).toBe(true);
  expect(session?.sameSite).toBe("Strict");
  const held = await readable(page);
  expect(held).not.toMatch(TOKEN);
  expect(held).not.toContain(session?.value ?? "");
  return session?.value ?? "";
}

/** Criteria 1 and 5: the invitation opens console under its policy and makes a project admin. */
async function redeemed(run: Run, admin: Person): Promise<void> {
  const opened = await admin.page.goto(run.invitation);
  const headers = opened?.headers() ?? {};
  expect(headers["content-security-policy"]).toBe(POLICY);
  expect(headers["x-frame-options"]).toBe("DENY");
  expect(headers["cross-origin-opener-policy"]).toBe("same-origin");
  await signIn(admin.page, run.admin);
  await inConsole(run, admin.page);
  await onlyTheSession(run, admin);
  const people = await run.stack.sql(
    "postgres",
    `SELECT issuer, length(subject) > 0 FROM person WHERE project_id = '${run.api.project}'`,
  );
  expect(people).toBe(`${value(run.printed, "issuer")}|t`);
}

/** console at the project's address with a session: signed in again when the last one expired. */
async function fresh(run: Run, page: Page): Promise<void> {
  await page.goto(run.console);
  const signInAt = page.getByRole("button", { name: /^Sign in at / });
  const you = page.getByRole("button", { name: "You, project admin" });
  await expect
    .poll(async () => (await signInAt.count()) + (await you.count()), { timeout: STEP_MS })
    .toBeGreaterThan(0);
  if ((await signInAt.count()) > 0) await signIn(page, run.admin);
  await inConsole(run, page);
}

/** Criterion 1: the invitation works once, and a person Dex knows who is no project admin is
 * refused at the project's console address, with no session and without becoming a person. */
async function refused(run: Run, other: Person): Promise<void> {
  await other.page.goto(run.invitation);
  await other.page.getByRole("button", { name: /^Sign in at / }).click();
  await expect
    .poll(() => other.page.getByRole("alert").textContent(), { timeout: STEP_MS })
    .toContain("already redeemed");
  expect(other.page.url()).toBe(run.invitation);
  await other.page.goto(run.console);
  await signIn(other.page, run.visitor);
  await other.page.waitForURL(`${run.console}?refused=not-admin`, { timeout: STEP_MS });
  await expect
    .poll(() => other.page.getByRole("heading", { level: 1 }).textContent())
    .toBe("This account can’t open this console");
  const cookies = await other.context.cookies(run.api.address);
  expect(cookies.map((cookie) => cookie.name)).not.toContain(SESSION_COOKIE);
  const people = await run.stack.sql(
    "postgres",
    `SELECT count(*) FROM person WHERE project_id = '${run.api.project}'`,
  );
  expect(people).toBe("1");
}

/** The confirming sign-in an act asks for, at Dex, from the dialog that asks it. */
async function confirmed(run: Run, page: Page): Promise<void> {
  await page.getByRole("button", { name: /^Continue with / }).click();
  await atDex(page, run.admin);
}

/** Approvals attack 22, extended: the app `clientId` added at the project's provider on the Apps
 * page, after a new sign-in that the act asks for; the page shows its secret once, which the
 * platform keeps only as its SHA-256, and the list then names it, added by the project admin. */
async function addedInConsole(run: Run, page: Page, clientId: string): Promise<string> {
  await fresh(run, page);
  await page.goto(`${run.console}apps`);
  await page.getByRole("button", { name: "Add an app", exact: true }).click();
  await page.getByRole("textbox", { name: /client id/ }).fill(clientId);
  await page.getByRole("button", { name: "Continue", exact: true }).click();
  await confirmed(run, page);
  const shown = page.locator("main pre code");
  await expect.poll(() => shown.count(), { timeout: STEP_MS }).toBe(1);
  const secret = (await shown.textContent()) ?? "";
  expect(secret).toMatch(UUID);
  run.secrets.set(clientId, secret);
  await page.getByRole("button", { name: /^Done/ }).click();
  await expect
    .poll(() => page.locator("main").innerText(), { timeout: STEP_MS })
    .toContain(`${clientId} was added at`);
  const kept = await run.stack.sql(
    "postgres",
    `SELECT encode(a.secret_hash, 'hex'), a.added_by = r.person_id FROM app_client a
       JOIN record_entry r ON r.project_id = a.project_id AND r.kind = 'invitation.redeemed'
     WHERE a.project_id = '${run.api.project}' AND a.client_id = '${clientId}'`,
  );
  expect(kept).toBe(`${createHash("sha256").update(secret).digest("hex")}|t`);
  return secret;
}

/** The test app, added on the Apps page; its server keeps the secret the page showed. */
async function appAdded(run: Run, page: Page): Promise<void> {
  run.app.given(await addedInConsole(run, page, run.app.client.id));
}

/** The notes app, added on the Apps page; the test gives it the secret the page showed, as a
 * project admin gives it to the app's server, through `run.sh app-secret`, which starts it. */
async function notesAppAdded(run: Run, page: Page): Promise<void> {
  const secret = await addedInConsole(run, page, run.notesApp.clientId);
  const started = Date.now();
  await run.stack.appSecret(run.api.project, secret);
  run.started.appMs = Date.now() - started;
}

/** Criterion 2: the version's changes as deployed, approved after a new sign-in; the call refused
 * before then waits for its approval, and a deploy with no change waits for no one. */
async function approved(run: Run, page: Page): Promise<void> {
  expect((await run.api.addNote("before the approval")).status).toBe(404);
  await page.goto(`${run.console}approve`);
  await expect
    .poll(() => page.locator("main").textContent(), { timeout: STEP_MS })
    .toContain("api.notes.example");
  const review = (await page.locator("main").textContent()) ?? "";
  expect(review).toContain("Adds a note with the given text");
  await page.getByRole("button", { name: "Approve", exact: true }).click();
  await confirmed(run, page);
  await page.waitForURL(`${run.console}approved/1`, { timeout: STEP_MS });
  await expect
    .poll(() => page.getByRole("heading", { level: 1 }).textContent())
    .toContain("Approved. Version 1 may do what it asked");
  const second = await run.xor.deploy(EXAMPLE, run.api.project);
  expect(second).toContain("Version 2 runs. No change waits for a project admin.");
}

/** Criterion 3: the key, typed into the page after a new sign-in, sealed there and kept nowhere. */
async function entered(run: Run, page: Page): Promise<void> {
  await page.goto(`${run.console}systems/notes`);
  await page.getByRole("button", { name: "Enter key", exact: true }).click();
  await confirmed(run, page);
  const field = page.locator("input[type=password]");
  await field.fill(run.key, { timeout: STEP_MS });
  await page.getByRole("button", { name: "Seal and save" }).click();
  await page.waitForURL(`${run.console}systems/notes/sealed`, { timeout: STEP_MS });
  const held = await page.evaluate(() =>
    [
      document.documentElement.outerHTML,
      JSON.stringify({ ...localStorage }),
      JSON.stringify({ ...sessionStorage }),
    ].join(" "),
  );
  expect(held).not.toContain(run.key);
}

/** The model provider's key, typed into its page after a new sign-in and sealed there; a deploy then
 * says no provider needs a key. */
async function modelKeyEntered(run: Run, page: Page): Promise<void> {
  await fresh(run, page);
  await page.goto(`${run.console}models/${PROVIDER}`);
  await page.getByRole("button", { name: "Enter key", exact: true }).click();
  await confirmed(run, page);
  await page.locator("input[type=password]").fill(run.modelKey, { timeout: STEP_MS });
  await page.getByRole("button", { name: "Seal and save" }).click();
  await page.waitForURL(`${run.console}models/${PROVIDER}/sealed`, { timeout: STEP_MS });
  const held = await page.evaluate(() => document.documentElement.outerHTML);
  expect(held).not.toContain(run.modelKey);
  const third = await run.xor.deploy(EXAMPLE, run.api.project);
  expect(third).toContain("Version 3 runs. No change waits for a project admin.");
  expect(third).not.toContain("needs a key");
}

/** The model provider's key revoked after a new sign-in, shown as confirmed. */
async function modelKeyRevoked(run: Run, page: Page): Promise<void> {
  await fresh(run, page);
  await page.goto(`${run.console}models/${PROVIDER}`);
  await page.getByRole("button", { name: "Revoke", exact: true }).click();
  await page.getByRole("button", { name: "Revoke key" }).click();
  await atDex(page, run.admin);
  await page.waitForURL(`${run.console}models/${PROVIDER}`, { timeout: STEP_MS });
  await expect
    .poll(() => page.locator("main").textContent(), { timeout: STEP_MS })
    .toContain("Revoked. Confirmed");
}

/** The agent's side of the flow: the app's client of the project's sessions, at the test model
 * provider, and the session it talks in. */
interface Talking {
  agents: Agents;
  talk: Talk;
}

/** Criteria 3 and 4: the app talks to the agent, which adds a note once its write is approved and
 * lists the notes at once. */
async function talked(run: Run): Promise<Talking> {
  const app = client({
    platform: run.api.address,
    project: run.api.project,
    token: run.app.token,
    reconnectMs: 200,
  });
  const agentRun: Agents = {
    stack: run.stack,
    api: run.api,
    app,
    model: run.model,
    notes: run.notes,
    notesKey: run.key,
    reported: [],
  };
  const talk = await Talk.open(app, agents.AGENT);
  const note = await agents.addedNote(agentRun, talk);
  await agents.listed(agentRun, talk, note);
  return { agents: agentRun, talk };
}

/** Criterion 2 and credentials attack 11 in part: every model call carried the key entered for
 * the provider, and no prompt holds either key. */
async function onlyInItsHeader(run: Run, { agents: agentRun }: Talking): Promise<void> {
  const forms = new Map([...formsOf(run.key), ...formsOf(run.modelKey)]);
  await agents.keyOnlyInItsHeader(agentRun, run.modelKey, (...texts) => echoed(forms, ...texts));
}

/** Asks for a call of `add_note`, approves its write once the run waits for it, if it gets there,
 * and waits it out. */
async function call(run: Run, note: string): Promise<{ id: string; state: string; body: string }> {
  const asked = await run.api.addNote(note);
  expect(asked.status).toBe(202);
  expect(text(asked.body, "state")).toBe("queued");
  const id = text(asked.body, "id");
  const approval = await run.api.waiting(id);
  if (approval !== undefined) expect((await run.api.approve(approval)).status).toBe(200);
  return { id, ...(await run.api.finished(id)) };
}

/** Criterion 3: an approved call reaches the notes API with the key entered, the only one it
 * opens with, which the tool's answer does not show; and the call's record entry is no later than
 * the moment the notes API received the note. */
async function called(run: Run): Promise<void> {
  const note = `sealed in the browser ${process.pid}`;
  const done = await call(run, note);
  expect(done.state).toBe("succeeded");
  expect(done.body).not.toContain(run.key);
  const kept = await notesWith(run.notes, run.key, note);
  expect(kept.map((each) => each.text)).toEqual([note]);
  const recordedFirst = await run.stack.sql(
    "postgres",
    `SELECT recorded_at <= '${kept[0]?.receivedAt}'::timestamptz FROM record_entry WHERE project_id = '${run.api.project}' AND run_id = '${done.id}' AND kind = 'external_call'`,
  );
  expect(recordedFirst).toBe("t");
}

/** Quality attribute 4: while the record store refuses every external call's entry, an approved
 * write fails and nothing reaches the notes API. */
async function unrecorded(run: Run): Promise<void> {
  await run.stack.sql(
    "postgres",
    "CREATE FUNCTION refuse_external_call() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.kind = 'external_call' THEN RAISE EXCEPTION 'refused'; END IF; RETURN NEW; END $$; CREATE TRIGGER refuse_external_call BEFORE INSERT ON record_entry FOR EACH ROW EXECUTE FUNCTION refuse_external_call();",
  );
  const note = `never recorded ${process.pid}`;
  try {
    expect((await call(run, note)).state).toBe("failed");
  } finally {
    await run.stack.sql(
      "postgres",
      "DROP TRIGGER refuse_external_call ON record_entry; DROP FUNCTION refuse_external_call();",
    );
  }
  expect(await notesWith(run.notes, run.key, note)).toEqual([]);
}

/** Criterion 4: the key revoked after a new sign-in, shown as confirmed; no call leaves with it
 * afterwards, and the record names who acted and the revocation behind the refusal. */
async function revoked(run: Run, page: Page): Promise<void> {
  await fresh(run, page);
  await page.goto(`${run.console}systems/notes`);
  await page.getByRole("button", { name: "Revoke", exact: true }).click();
  await page.getByRole("button", { name: "Revoke key" }).click();
  await atDex(page, run.admin);
  await page.waitForURL(`${run.console}systems/notes`, { timeout: STEP_MS });
  await expect
    .poll(() => page.locator("main").textContent(), { timeout: STEP_MS })
    .toContain("Revoked. Confirmed");
  const note = `after the revocation ${process.pid}`;
  const done = await call(run, note);
  expect(done.state).toBe("failed");
  expect(await notesWith(run.notes, run.key, note)).toEqual([]);
  const project = run.api.project;
  // The acts of a person no run or session holds: a project admin's, and the end user's call
  // refused before the version's changes gave its tool a Grant, recorded with that person.
  const acted = await run.stack.sql(
    "postgres",
    `SELECT string_agg(kind, ' ' ORDER BY id) FROM record_entry WHERE project_id = '${project}' AND person_id IS NOT NULL AND run_id IS NULL AND session_id IS NULL`,
  );
  expect(acted.split(" ")).toEqual([
    "invitation.redeemed",
    "app.added",
    "tool_call.refused",
    "changes.approved",
    "credential.entered",
    "credential.entered",
    "app.added",
    "credential.revoked",
    "credential.revoked",
  ]);
  const refusal = await run.stack.sql(
    "postgres",
    `SELECT count(*) FROM record_entry WHERE project_id = '${project}' AND run_id = '${done.id}' AND kind = 'call.refused' AND revocation_id IS NOT NULL`,
  );
  expect(refusal).toBe("1");
}

/** Criterion 1: signing out ends the session, a copy of its cookie opens nothing, and signing in
 * again at the project's console address works. */
async function signedOut(run: Run, admin: Person): Promise<void> {
  const copied = await onlyTheSession(run, admin);
  await admin.page.getByRole("button", { name: "You, project admin" }).click();
  await admin.page.getByRole("menuitem", { name: "Sign out" }).click();
  await expect
    .poll(() => admin.page.getByRole("heading", { level: 1 }).textContent(), { timeout: STEP_MS })
    .toBe("Sign in to the project’s console");
  expect(await run.api.sessionWith(copied)).toBe(401);
  await signIn(admin.page, run.admin);
  await inConsole(run, admin.page);
}

/** Criterion 1: once the session expires, its cookie opens nothing and console asks for a sign-in,
 * which works again. */
async function expired(run: Run, admin: Person): Promise<void> {
  const session = await onlyTheSession(run, admin);
  expect(await run.api.refusedOnceExpired(session, LIFETIME_SECONDS * 1000 + STEP_MS)).toBe(401);
  await admin.page.reload();
  await expect
    .poll(() => admin.page.getByRole("heading", { level: 1 }).textContent(), { timeout: STEP_MS })
    .toBe("Sign in to the project’s console");
  await signIn(admin.page, run.admin);
  await inConsole(run, admin.page);
}

/** What conductor's rows of the project hold that a secret could hide in, beside the database's
 * dump: session events, the record's content, the runs' inputs and the steps' facts, as text. */
async function projectRows(run: Run): Promise<string[]> {
  const project = `'${run.api.project}'`;
  return Promise.all(
    [
      `SELECT coalesce(string_agg(body::text, ' '), '') FROM session_event WHERE project_id = ${project}`,
      `SELECT coalesce(string_agg(body, ' '), '') FROM record_content WHERE project_id = ${project}`,
      `SELECT coalesce(string_agg(input::text, ' '), '') FROM run WHERE project_id = ${project}`,
      `SELECT coalesce(string_agg(facts, ' '), '') FROM step WHERE project_id = ${project}`,
    ].map((statement) => run.stack.sql("postgres", statement)),
  );
}

/** The header every platform token the signing key signs begins with, in base64url, as the test
 * app's token has it: EdDSA, `at+jwt`, and the RFC 7638 thumbprint of the key in conductor's file,
 * which conductor publishes among its keys. */
async function tokenHeader(run: Run, file: string): Promise<string> {
  const [header = ""] = (await run.app.token()).split(".");
  const kid = signingKeyId(file);
  const decoded: unknown = JSON.parse(Buffer.from(header, "base64url").toString("utf8"));
  expect(decoded).toEqual({ alg: "EdDSA", typ: "at+jwt", kid });
  const published = await fetch(`${run.api.address}/v1/token/keys`);
  expect(await published.text()).toContain(`"kid":"${kid}"`);
  return header;
}

/** The answers but those of the acts that showed each app's secret, which each showed once. */
function withoutShownSecrets(run: Run, answers: string[]): string[] {
  const secrets = [...run.secrets.values()];
  const showing = answers.filter((answer) => secrets.some((secret) => answer.includes(secret)));
  expect(showing.map((answer) => text(answer, "secret")).sort()).toEqual(secrets.sort());
  return answers.filter((answer) => !showing.includes(answer));
}

/** Every place the stack, the browsers and the model keep text, by its name: each container's log
 * and OpenBao's audit log; each container's configuration but the notes API's, the external system
 * that holds its own keys; both databases; the project's rows; every answer a browser, the test
 * app or its streams got; and every prompt. */
async function placesOf(run: Run, given: string[]): Promise<Map<string, string[]>> {
  const logs = await run.stack.logs();
  const units = ["conductor", "vault", "egress", "sandbox", "app"].map(
    (unit) => `${run.stack.name}-${unit}-1`,
  );
  expect([...logs.keys()]).toEqual(expect.arrayContaining(units));
  const places = new Map([...logs].map(([name, log]) => [`the log of ${name}`, [log]]));
  const configurations = await run.stack.configurations();
  expect(mounting(configurations, "/token-keys")).toEqual([`${run.stack.name}-conductor-1`]);
  configurations.delete(`${run.stack.name}-notes-1`);
  for (const [name, inspected] of configurations) {
    places.set(`the configuration of ${name}`, [inspected]);
  }
  for (const database of ["postgres", "vault"]) {
    const rows = await run.stack.dump(database);
    expect(rows).toContain(run.api.project);
    places.set(`the database ${database}`, [rows]);
  }
  const rows = await projectRows(run);
  expect(rows.join(" ")).toContain("buy milk");
  places.set("the project's rows", rows);
  // Chromium never finishes loading the body of a fetch its page leaves unread, as the app's page
  // leaves the acknowledgement of each message the end user sends; the search reads each again,
  // once every other answer is read whole.
  const acknowledged = `POST ${run.notesApp.address}/api/messages 202`;
  await expect
    .poll(() => run.watch.unreadAnswers(), { timeout: STEP_MS })
    .toEqual([acknowledged, acknowledged]);
  const answers = [...run.watch.answers(), ...run.api.answers, ...given];
  places.set("an answer", withoutShownSecrets(run, answers));
  places.set(
    "a prompt",
    (await run.model.requests()).map((request) => request.body),
  );
  return places;
}

/** The acknowledgement of each message the end user sent the notes app, read again in its page:
 * the app answers a message sent again by its id as it answered it first, and never starts a
 * second turn, so the page then reads the answer whose first copy it left unread. */
async function acknowledgedAgain(run: Run, page: Page): Promise<void> {
  const texts = [APPROVED_NOTE, REJECTED_NOTE].map((note) => `'add a note ${note}'`).join(", ");
  const sent = await run.stack.sql(
    "postgres",
    `SELECT coalesce(json_agg(json_build_object('id', body->>'id', 'text', body->>'text')
       ORDER BY seq), '[]')
     FROM session_event WHERE project_id = '${run.api.project}' AND kind = 'message'
      AND body->>'text' IN (${texts})`,
  );
  const messages = JSON.parse(sent) as { id: string; text: string }[];
  expect(messages).toHaveLength(2);
  for (const message of messages) {
    const again = await page.evaluate(async (body) => {
      const headers = { "content-type": "application/json" };
      const answer = await fetch("/api/messages", { method: "POST", headers, body });
      return `${answer.status} ${await answer.text()}`;
    }, JSON.stringify(message));
    expect(again).toMatch(/^202 \{"seq":\d+\}$/);
  }
}

/** Criteria 2, 3 and 5, credentials attack 15, and credentials attack 11 in part: both keys
 * entered, both apps' secrets and the key platform tokens are signed with, in none of their forms,
 * and the header every platform token begins with, in no log of any unit or of the notes app, no
 * container's configuration, no row of either database, no session event, record content, run
 * input or step, no answer but the one that showed an app's secret, and no prompt; only conductor
 * mounts the key's file; no token in any answer, and no policy violation in console or in the
 * app. */
async function searched(run: Run, endUser: Page, given: string[]): Promise<void> {
  await acknowledgedAgain(run, endUser);
  const places = await placesOf(run, given);
  const file = await run.stack.tokenKeys();
  const header = await tokenHeader(run, file);
  const listed = await run.stack.sql("postgres", "SELECT project_id FROM project");
  const projects = listed.split("\n").filter((id) => id !== "");
  const keys = await stackKeys(run.stack, await run.stack.configurations(), projects);
  const sought: Sought[] = [
    ...keys,
    { name: "the notes API's key", forms: formsOf(run.key) },
    { name: "the model key", forms: formsOf(run.modelKey) },
    ...[...run.secrets].map(([app, secret]) => ({
      name: `${app}'s secret`,
      forms: formsOf(secret),
    })),
    { name: "the platform tokens' signing key", forms: signingKeyForms(file) },
    { name: "the platform tokens' header", forms: new Map([["in base64url", header]]) },
  ];
  expect(found(places, sought)).toEqual([]);
  const answers = places.get("an answer") ?? [];
  expect(answers.filter((answer) => TOKEN.test(answer))).toEqual([]);
  expect(run.watch.violations).toEqual([]);
}

/** The notes app as its end user, the person Dex knows who is no project admin, uses it. */
function inNotesApp(run: Run, person: Person): NotesApp {
  return {
    stack: run.stack,
    project: run.api.project,
    address: run.notesApp.address,
    user: run.visitor,
    person,
    notes: run.notes,
    notesKey: run.key,
  };
}

/** Writes `figures` as `name` beside the stack's other measurements, and prints them. */
async function written(name: string, figures: unknown): Promise<void> {
  const text = JSON.stringify(figures);
  await writeFile(join(SCRATCH, name), `${text}\n`);
  console.log(text);
}

describe("console", () => {
  const stack = new Stack(
    `xor-e2e-console-${process.pid}`,
    `${LIFETIME_SECONDS}s`,
    MODEL_CALL_TIME,
  );
  let run: Run | undefined;
  let signedIn: Xor | undefined;
  let people: People | undefined;
  let talking: Talking | undefined;
  let failed: string | undefined;

  beforeAll(async () => {
    const at = new Date();
    const printed = await stack.up();
    const started = { at, upMs: Date.now() - at.getTime() };
    const xor = await Xor.in(SCRATCH, value(printed, "platform"));
    await xor.login(value(printed, "operator credential"));
    signedIn = xor;
    const browser = await chromium.launch();
    run = { ...(await deployed(stack, printed, xor)), browser, started };
    people = {
      admin: await run.watch.person(browser),
      other: await run.watch.person(browser),
      endUser: await run.watch.person(browser),
    };
  });

  // Each step whatever the one before did, so the keychain's entry and the stack always go.
  afterAll(async () => {
    const contexts = [people?.admin, people?.other, people?.endUser].map((one) => one?.context);
    await Promise.allSettled(contexts.map((context) => context?.close()));
    await Promise.allSettled([run?.browser.close(), signedIn?.logout()]);
    await stack.down();
  });

  /** One step of the flow, which goes on from where the one before left it: once a step fails,
   * every later one fails naming it. */
  function step(name: string, act: (run: Run, people: People) => Promise<void>): void {
    it(name, async () => {
      if (run === undefined || people === undefined) throw new Error("the stack did not start");
      if (failed !== undefined) throw new Error(`an earlier step failed: ${failed}`);
      try {
        await act(run, people);
      } catch (error) {
        failed = name;
        throw error;
      }
    });
  }

  /** A measurement, with XOR_E2E_MEASURE=1 only, once every step before it passed. */
  function measure(name: string, act: (run: Run) => Promise<void>): void {
    it.runIf(process.env.XOR_E2E_MEASURE === "1")(name, async () => {
      if (run === undefined) throw new Error("the stack did not start");
      if (failed !== undefined) throw new Error(`an earlier step failed: ${failed}`);
      await act(run);
    });
  }

  /** The agent's side, once its step began it. */
  function agentSide(): Talking {
    if (talking === undefined) throw new Error("the app never talked to the agent");
    return talking;
  }

  step("lets a project admin govern a deployed project", async (on, { admin, other }) => {
    await redeemed(on, admin);
    await refused(on, other);
    await appAdded(on, admin.page);
    await approved(on, admin.page);
    await entered(on, admin.page);
    await called(on);
  });

  step("sends nothing the record store refuses to record", async (on) => {
    await unrecorded(on);
  });

  step(
    "lets nothing reach a unit or a store but TLS 1.3 with the stack's authority",
    async (on) => {
      await onlyTls(on.stack);
    },
  );

  step("keeps sandbox's network from every store and the internet", async (on) => {
    await sandboxWalled(on.stack);
  });

  step("keeps a project's process from another's and from sandbox's own", async (on) => {
    expect((await call(on, `walled in ${process.pid}`)).state).toBe("succeeded");
    await processesWalled(on.stack, on.api.project);
  });

  step("lets an app talk to the agent once its model key is entered", async (on, { admin }) => {
    await modelKeyEntered(on, admin.page);
    talking = await talked(on);
  });

  step("still makes a write a model was told to make wait for its approval", async () => {
    await agents.aWriteStillWaits(agentSide().agents);
  });

  step("gives a client that reconnects mid-answer every durable event once", async () => {
    await agents.reconnected(agentSide().agents, agentSide().talk);
  });

  step("reads the answer egress recorded once conductor comes back mid-answer", async () => {
    await agents.conductorStopped(agentSide().agents, agentSide().talk);
  });

  step("asks again a model call egress lost mid-answer, as a new attempt", async () => {
    await agents.egressStopped(agentSide().agents, agentSide().talk);
  });

  step("meters each answered model call once, as the model reported it", async () => {
    await agents.reconciled(agentSide().agents);
  });

  step(
    "lets a project admin add the notes app in console, which shows its secret once",
    async (on, { admin }) => {
      await notesAppAdded(on, admin.page);
    },
  );

  step("signs the end user in to the notes app through Dex", async (on, { endUser }) => {
    await notesApp.signedIn(inNotesApp(on, endUser));
  });

  step(
    "shows the end user a write's exact effect, and sends it once when they approve",
    async (on, { endUser }) => {
      await notesApp.approved(inNotesApp(on, endUser), APPROVED_NOTE);
    },
  );

  step(
    "sends nothing once the end user rejects a write, and the agent says so",
    async (on, { endUser }) => {
      await notesApp.rejected(inNotesApp(on, endUser), REJECTED_NOTE);
    },
  );

  step("meters every call once, the usage the operation API answers as the record", async (on) => {
    const metered = {
      stack: on.stack,
      platform: on.api.address,
      operator: on.operator,
      project: on.api.project,
    };
    await usage.reconciled(metered, on.started.at);
  });

  measure("measures the time the platform adds per tool call, 50 at once", async () => {
    // The first 50 meet `sandbox` starting the project's process again after it idled out, so
    // it loads the project's kept compiled component; the next 50 follow at once, as a project
    // in use meets them.
    const { agents: on } = agentSide();
    await on.stack.idled(on.api.project, IDLED_WITHIN);
    const cold = await measured(on);
    const warm = await measured(on);
    await written("latency.json", { cold, warm });
  });

  measure(
    "measures an exchange, writes 50 at once, a component compiled again and a local start",
    async (on) => {
      const { agents: agentRun } = agentSide();
      const exchange = await exchanges(on.app);
      const approved = await writes(agentRun);
      const recompiled = await recompiles(agentRun, () =>
        changedDeployed(on.xor, EXAMPLE, on.api.project),
      );
      const { upMs, appMs } = on.started;
      await written("measured.json", { exchange, writes: approved, recompiled, upMs, appMs });
    },
  );

  step("sends every model call with the key entered, and puts it in no prompt", async (on) => {
    await onlyInItsHeader(on, agentSide());
  });

  step(
    "sends no model call with a model key once its revocation is confirmed",
    async (on, { admin }) => {
      await modelKeyRevoked(on, admin.page);
      await agents.refusedOnceRevoked(agentSide().agents, agentSide().talk);
    },
  );

  step(
    "revokes the notes API key, then signs out and in, also once expired",
    async (on, { admin }) => {
      await revoked(on, admin.page);
      await signedOut(on, admin);
      await expired(on, admin);
    },
  );

  step(
    "keeps every key, app secret and the token signing key out of every log, row and answer",
    async (on, { endUser }) => {
      await searched(on, endUser.page, talking?.talk.given ?? []);
    },
  );
});
