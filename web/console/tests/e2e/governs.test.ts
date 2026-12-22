// A project admin governs a deployed project in console, and an app talks to its agent, end to end
// on one machine: the local stack under a Compose project of the test's own, with a short console
// session and a short time for egress to read a model's answer; `xor` signs in, creates a project
// trusting the stack's Dex and deploys `examples/notes`, which says its model provider needs a key,
// and whose component is placed as the walking skeleton's is; then Chromium, through Dex for each
// sign-in, redeems the invitation, approves the version's changes, enters the notes API's key
// sealed in the browser, while the platform API makes the calls; enters the model provider's key
// the same way, and an app talks to the agent through `@aikuora/xor/client`, at the test model
// provider (`agents.ts`), until the model key is revoked; then the notes API's key is revoked, the
// admin signs out, and signs in again after signing out and after the session expired. It fails on
// any content-security-policy violation, and, after the flow, searches every log, both databases,
// every answer and every prompt for both keys it entered, raw and in each encoding an echo could
// carry them in: the notes API's is one it accepts that never enters vault's configuration, so a
// call that carried it used the sealed one. Each step is a test of its own, named for what it
// shows, and goes on from where the one before left the stack. With XOR_E2E_MEASURE=1 it also
// measures the time the platform adds per tool call with 50 calls at once (`latency.ts`), prints
// it and writes it to target/e2e/console/latency.json.
// `moon run repo:e2e` runs it; it needs Docker, Chromium and the system's keychain.
import { randomBytes } from "node:crypto";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";

import { client } from "@aikuora/xor/client";
import { chromium } from "playwright";
import type { Browser, Page } from "playwright";
import { afterAll, beforeAll, describe, expect, it } from "vite-plus/test";

import { standard } from "../../../../examples/notes/xor/models/standard.ts";
import * as agents from "./agents.ts";
import type { Agents } from "./agents.ts";
import { POLICY, SESSION_COOKIE, Watch, atDex } from "./browser.ts";
import type { DexUser, Person } from "./browser.ts";
import { Platform, notesWith, text } from "./calls.ts";
import { measured } from "./latency.ts";
import { TestModel } from "./model.ts";
import { ROOT, Stack } from "./stack.ts";
import type { Printed } from "./stack.ts";
import { Talk } from "./talk.ts";
import { Xor } from "./xor.ts";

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
/** An ID token or an access token, as Dex signs them: a JSON Web Token. */
const TOKEN = /eyJ[\w-]+\.eyJ[\w-]+\./;

interface Run {
  stack: Stack;
  printed: Printed;
  xor: Xor;
  browser: Browser;
  watch: Watch;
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
}

function value(printed: Printed, label: string): string {
  const found = printed.get(label);
  if (found === undefined) throw new Error(`run.sh up printed no ${label}`);
  return found;
}

/** The stack, `xor` signed in, the project created and deployed, its component placed. */
async function deployed(stack: Stack, printed: Printed, xor: Xor): Promise<Omit<Run, "browser">> {
  const platform = xor.platform;
  const client = { id: value(printed, "client id"), secret: value(printed, "client secret") };
  const project = await xor.createProject("notes", value(printed, "issuer"), client);
  const first = await xor.deploy(EXAMPLE, project.id);
  expect(first).toContain("Version 1 runs.");
  expect(first).toContain("wait for a project admin:");
  expect(first).toContain(`+ provider ${PROVIDER}, kind anthropic (needs a key)`);
  await stack.tool(project.id, EXAMPLE);
  const control = `http://127.0.0.1:${await stack.port("model")}`;
  return {
    stack,
    printed,
    xor,
    watch: new Watch(platform),
    api: new Platform(platform, project.id),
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
  const held = await page.evaluate(() =>
    [
      document.cookie,
      JSON.stringify({ ...localStorage }),
      JSON.stringify({ ...sessionStorage }),
    ].join(" "),
  );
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
  const app = client({ platform: run.api.address, project: run.api.project, reconnectMs: 200 });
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

/** Asks for a call of `add_note`, which waits for its approval, approves it and waits it out. */
async function call(run: Run, note: string): Promise<{ id: string; state: string; body: string }> {
  const asked = await run.api.addNote(note);
  expect(asked.status).toBe(202);
  expect(text(asked.body, "state")).toBe("waiting");
  const id = text(asked.body, "id");
  expect((await run.api.approve(text(asked.body, "approval_id"))).status).toBe(200);
  return { id, ...(await run.api.finished(id)) };
}

/** Criterion 3: an approved call reaches the notes API with the key entered, which the tool's
 * answer does not show. */
async function called(run: Run): Promise<void> {
  const note = `sealed in the browser ${process.pid}`;
  const done = await call(run, note);
  expect(done.state).toBe("succeeded");
  expect(done.body).not.toContain(run.key);
  expect(await notesWith(run.notes, run.key, note)).toEqual([{ text: note, key: "entered" }]);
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
  const acted = await run.stack.sql(
    "postgres",
    `SELECT string_agg(kind, ' ' ORDER BY id) FROM record_entry WHERE project_id = '${project}' AND person_id IS NOT NULL`,
  );
  expect(acted.split(" ")).toEqual([
    "invitation.redeemed",
    "changes.approved",
    "credential.entered",
    "credential.entered",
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

/** The key in each form attack 10 of `security/credentials.md` lists for an echo, by name: raw,
 * base64 standard and URL-safe, each with and without padding, percent-encoded and form-encoded
 * (`application/x-www-form-urlencoded`, a space as `+`); a form the same as one before it is left out. */
function formsOf(key: string): ReadonlyMap<string, string> {
  const base64 = Buffer.from(key).toString("base64");
  const url = Buffer.from(key).toString("base64url");
  const forms: [string, string][] = [
    ["raw", key],
    ["base64", base64],
    ["unpadded base64", base64.replace(/=+$/, "")],
    ["URL-safe base64", url.padEnd(Math.ceil(url.length / 4) * 4, "=")],
    ["unpadded URL-safe base64", url],
    ["percent-encoded", encodeURIComponent(key)],
    ["form-encoded", new URLSearchParams({ key }).toString().slice("key=".length)],
  ];
  const kept = new Map<string, string>();
  for (const [name, form] of forms) {
    if (![...kept.values()].includes(form)) kept.set(name, form);
  }
  return kept;
}

/** The names of the forms of the key any of `texts` holds. */
function echoed(forms: ReadonlyMap<string, string>, ...texts: string[]): string[] {
  return [...forms]
    .filter(([, form]) => texts.some((text) => text.includes(form)))
    .map(([name]) => name);
}

/** What the agents' rows hold that a key could hide in: session events, the record's content and
 * the runs' inputs, as text. */
async function agentRows(run: Run): Promise<string[]> {
  const project = `'${run.api.project}'`;
  return Promise.all(
    [
      `SELECT coalesce(string_agg(body::text, ' '), '') FROM session_event WHERE project_id = ${project}`,
      `SELECT coalesce(string_agg(body, ' '), '') FROM record_content WHERE project_id = ${project}`,
      `SELECT coalesce(string_agg(input::text, ' '), '') FROM run WHERE project_id = ${project}`,
    ].map((statement) => run.stack.sql("postgres", statement)),
  );
}

/** Where each form of `key` is found among `places`, each named by where it is. */
function soughtIn(places: ReadonlyMap<string, string[]>, which: string, key: string): string[] {
  const forms = formsOf(key);
  return [...places].flatMap(([where, texts]) =>
    echoed(forms, ...texts).map((form) => `${which} ${form} in ${where}`),
  );
}

/** Criteria 2, 3 and 5, and credentials attack 11 in part: both keys, in none of their forms, in no
 * log of any unit, no row of either database, no session event, record content or run input, no
 * answer and no prompt; no token in any answer, and no policy violation anywhere. */
async function searched(run: Run, given: string[]): Promise<void> {
  const logs = await run.stack.logs();
  const units = ["conductor", "vault", "egress", "sandbox"].map(
    (unit) => `${run.stack.name}-${unit}-1`,
  );
  expect([...logs.keys()]).toEqual(expect.arrayContaining(units));
  const places = new Map([...logs].map(([name, log]) => [`the log of ${name}`, [log]]));
  for (const database of ["postgres", "vault"]) {
    const rows = await run.stack.dump(database);
    expect(rows).toContain(run.api.project);
    places.set(`the database ${database}`, [rows]);
  }
  const sessions = await agentRows(run);
  expect(sessions.join(" ")).toContain("buy milk");
  places.set("an agent's rows", sessions);
  const answers = [...(await run.watch.platformAnswers()), ...run.api.answers, ...given];
  places.set("an answer", answers);
  places.set(
    "a prompt",
    (await run.model.requests()).map((request) => request.body),
  );
  const found = [
    ...soughtIn(places, "the notes API's key", run.key),
    ...soughtIn(places, "the model key", run.modelKey),
  ];
  expect(found).toEqual([]);
  expect(answers.filter((answer) => TOKEN.test(answer))).toEqual([]);
  expect(run.watch.violations).toEqual([]);
}

describe("console", () => {
  const stack = new Stack(
    `xor-e2e-console-${process.pid}`,
    `${LIFETIME_SECONDS}s`,
    MODEL_CALL_TIME,
  );
  let run: Run | undefined;
  let signedIn: Xor | undefined;
  let people: { admin: Person; other: Person } | undefined;
  let talking: Talking | undefined;
  let failed: string | undefined;

  beforeAll(async () => {
    const printed = await stack.up();
    const xor = await Xor.in(SCRATCH, value(printed, "platform"));
    await xor.login(value(printed, "operator credential"));
    signedIn = xor;
    run = { ...(await deployed(stack, printed, xor)), browser: await chromium.launch() };
    people = {
      admin: await run.watch.person(run.browser),
      other: await run.watch.person(run.browser),
    };
  });

  // Each step whatever the one before did, so the keychain's entry and the stack always go.
  afterAll(async () => {
    const contexts = [people?.admin.context, people?.other.context];
    await Promise.allSettled(contexts.map((context) => context?.close()));
    await Promise.allSettled([run?.browser.close(), signedIn?.logout()]);
    await stack.down();
  });

  /** One step of the flow, which goes on from where the one before left it: once a step fails,
   * every later one fails naming it. */
  function step(
    name: string,
    act: (run: Run, people: { admin: Person; other: Person }) => Promise<void>,
  ): void {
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

  /** The agent's side, once its step began it. */
  function agentSide(): Talking {
    if (talking === undefined) throw new Error("the app never talked to the agent");
    return talking;
  }

  step("lets a project admin govern a deployed project", async (on, { admin, other }) => {
    await redeemed(on, admin);
    await refused(on, other);
    await approved(on, admin.page);
    await entered(on, admin.page);
    await called(on);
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

  it.runIf(process.env.XOR_E2E_MEASURE === "1")(
    "measures the time the platform adds per tool call, 50 at once",
    async () => {
      if (failed !== undefined) throw new Error(`an earlier step failed: ${failed}`);
      // The first 50 meet `sandbox` starting the project's process again after it idled out, so
      // it loads the project's kept compiled component; the next 50 follow at once, as a project
      // in use meets them.
      const { agents: run } = agentSide();
      await run.stack.idled(run.api.project, IDLED_WITHIN);
      const cold = await measured(run);
      const warm = await measured(run);
      const latency = JSON.stringify({ cold, warm });
      await writeFile(join(SCRATCH, "latency.json"), `${latency}\n`);
      console.log(latency);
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

  step("keeps both keys out of every log, row, answer, event and prompt", async (on) => {
    await searched(on, talking?.talk.given ?? []);
  });
});
