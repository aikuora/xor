// A project admin governs a deployed project in console, end to end on one machine: the local
// stack under a Compose project of the test's own, with a short console session; `xor` signs in,
// creates a project trusting the stack's Dex and deploys `examples/notes`, whose component is placed
// as the walking skeleton's is; then Chromium, through Dex for each sign-in, redeems the
// invitation, approves the version's changes, enters the notes API's key sealed in the browser and
// revokes it, while the platform API makes the calls; then signs out, and signs in again after
// signing out and after the session expired. It fails on any content-security-policy violation,
// and, after the flow, searches every log and both databases for the key it entered, raw and in
// each encoding an echo could carry it in: one the notes API accepts that never enters vault's
// configuration, so a call that carried it used the sealed one.
// `moon run repo:e2e` runs it; it needs Docker, Chromium and the system's keychain.
import { join } from "node:path";

import { chromium } from "playwright";
import type { Browser, BrowserContext, Page } from "playwright";
import { afterAll, beforeAll, describe, expect, it } from "vite-plus/test";

import { POLICY, SESSION_COOKIE, Watch, atDex } from "./browser.ts";
import type { DexUser, Person } from "./browser.ts";
import { Platform, notesWith, text } from "./calls.ts";
import { ROOT, Stack } from "./stack.ts";
import type { Printed } from "./stack.ts";
import { Xor } from "./xor.ts";

/** How long the stack's console sessions last: past the flow from the invitation to signing out. */
const LIFETIME_SECONDS = 60;
/** How long a page may take to reach a state, a round trip through Dex included. */
const STEP_MS = 30_000;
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
  await stack.tool(project.id, EXAMPLE);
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

/** Criteria 3 and 5: the key, in none of its forms, in no log of any unit, no row of either
 * database and no answer, no token in any answer, and no policy violation anywhere. */
async function searched(run: Run): Promise<void> {
  const forms = formsOf(run.key);
  const found: string[] = [];
  const logs = await run.stack.logs();
  const units = ["conductor", "vault", "egress", "sandbox"].map(
    (unit) => `${run.stack.name}-${unit}-1`,
  );
  expect([...logs.keys()]).toEqual(expect.arrayContaining(units));
  for (const [name, log] of logs) {
    for (const form of echoed(forms, log)) found.push(`the key ${form} in the log of ${name}`);
  }
  for (const database of ["postgres", "vault"]) {
    const rows = await run.stack.dump(database);
    expect(rows).toContain(run.api.project);
    for (const form of echoed(forms, rows))
      found.push(`the key ${form} in the database ${database}`);
  }
  const answers = [...(await run.watch.platformAnswers()), ...run.api.answers];
  for (const form of echoed(forms, ...answers))
    found.push(`the key ${form} in an answer of the platform API`);
  expect(found).toEqual([]);
  expect(answers.filter((answer) => TOKEN.test(answer))).toEqual([]);
  expect(run.watch.violations).toEqual([]);
}

describe("console", () => {
  const stack = new Stack(`xor-e2e-console-${process.pid}`, `${LIFETIME_SECONDS}s`);
  let run: Run | undefined;
  let signedIn: Xor | undefined;
  const people: BrowserContext[] = [];

  beforeAll(async () => {
    const printed = await stack.up();
    const xor = await Xor.in(SCRATCH, value(printed, "platform"));
    await xor.login(value(printed, "operator credential"));
    signedIn = xor;
    run = { ...(await deployed(stack, printed, xor)), browser: await chromium.launch() };
  });

  // Each step whatever the one before did, so the keychain's entry and the stack always go.
  afterAll(async () => {
    await Promise.allSettled(people.map((context) => context.close()));
    await Promise.allSettled([run?.browser.close(), signedIn?.logout()]);
    await stack.down();
  });

  it("lets a project admin govern a deployed project", async () => {
    if (run === undefined) throw new Error("the stack did not start");
    const admin = await run.watch.person(run.browser);
    const other = await run.watch.person(run.browser);
    people.push(admin.context, other.context);
    await redeemed(run, admin);
    await refused(run, other);
    await approved(run, admin.page);
    await entered(run, admin.page);
    await called(run);
    await revoked(run, admin.page);
    await signedOut(run, admin);
    await expired(run, admin);
    await searched(run);
  });
});
