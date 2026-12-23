// The notes web app as its end user meets it in Chromium: signing in through Dex at the app's own
// address, asking the agent to add a note, and answering the approval of the write's exact effect,
// which the app draws in the chat from the platform's interface tree; with what conductor kept of
// each turn, read in its database, and the notes the notes API keeps (the end-to-end package's
// `notes.ts`). The model is the test model provider with nothing scripted, so it picks `add_note`
// for "add a note <text>" and answers a tool's result with that result's text.
import type { Locator, Page } from "playwright";
import { expect } from "vite-plus/test";

import { POLICY, TOKEN, atDex, readable } from "./browser.ts";
import type { DexUser, Person } from "./browser.ts";
import { notesIn } from "../../../../services/conductor/tests/e2e/calls.ts";
import {
  approvedOnce,
  rejectedUnsent,
  waitsWithItsTree,
} from "../../../../services/conductor/tests/e2e/notes.ts";
import type { Stack } from "../../../../services/conductor/tests/e2e/stack.ts";

/** How long a page may take to reach a state, a round trip through Dex included. */
const STEP_MS = 30_000;
/** How long a turn may take to reach its approval, its tool's run included. */
const TURN_MS = 120_000;
/** The cookie the app keeps its session in, the only one it sets. */
const APP_SESSION = "__Host-notes_session";
/** The provider the local run's app names on its sign-in button. */
const PROVIDER = "Dex";
/** The write's request as the project declares it: its method, the connector's host and the
 * endpoint's path. */
const REQUEST = "POST https://api.notes.example/notes";
/** The question the approval opens on, which names its card. */
const QUESTION = "Let the assistant write to notes?";
export interface NotesApp {
  stack: Stack;
  project: string;
  /** The app's address, as a browser reaches it. */
  address: string;
  /** Its end user, and their browser. */
  user: DexUser;
  person: Person;
  /** The notes API's address, and the key a project admin entered for it. */
  notes: string;
  notesKey: string;
}

/** Criterion 1 in the app: its sign-in page, under the app's policy, leads to Dex; back in the
 * chat, the bar names the person, whose browser holds only the app's HttpOnly session, no token. */
export async function signedIn(app: NotesApp): Promise<void> {
  const { context, page } = app.person;
  const opened = await page.goto(app.address);
  expect(opened?.headers()["content-security-policy"]).toBe(POLICY);
  await page.getByRole("button", { name: `Continue with ${PROVIDER}` }).click();
  await atDex(page, app.user);
  const named = page.getByRole("button", { name: `${app.user.email}, signed in` });
  await expect.poll(() => named.count(), { timeout: STEP_MS }).toBe(1);
  const cookies = await context.cookies(app.address);
  expect(cookies.map((cookie) => cookie.name)).toEqual([APP_SESSION]);
  expect(cookies[0]?.httpOnly).toBe(true);
  expect(await readable(page)).not.toMatch(TOKEN);
}

/** Sends `message` from the chat's field; the approval the chat then draws, its `index`th, once
 * it can be answered. */
async function waitingAfter(page: Page, message: string, index: number): Promise<Locator> {
  await page.getByRole("textbox", { name: /^Message/ }).fill(message);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  const card = page.getByRole("article").nth(index);
  const approve = card.getByRole("button", { name: "Approve", exact: true });
  await expect.poll(() => approve.count(), { timeout: TURN_MS }).toBe(1);
  return card;
}

/** Criterion 2: the card opens on the question and the value exactly as it leaves, its request
 * folded under "Details", which opens on the endpoint at the connector's host; the tree the
 * session's event carries says the same, with the tool's description; nothing reached the notes
 * API, and both the run and the session wait. */
async function exactEffect(
  app: NotesApp,
  card: Locator,
  message: string,
  text: string,
): Promise<void> {
  const shown = await card.innerText();
  expect(shown).toContain(QUESTION);
  expect(shown).toContain(JSON.stringify(text));
  expect(shown).not.toContain(REQUEST);
  await card.getByRole("button", { name: /^Details/ }).click();
  await expect.poll(() => card.innerText(), { timeout: STEP_MS }).toContain(REQUEST);
  await waitsWithItsTree(app, message, text);
}

/** What the chat shows of its main part. */
function chat(page: Page): Promise<string> {
  return page.locator("main").innerText();
}

/** Criteria 2 and 3: asked to add the note `text`, the agent's write waits with its exact effect
 * shown; approved, it leaves once, the notes API keeps the note once, and the agent's answer, which
 * carries the tool's result, is in the chat. */
export async function approved(app: NotesApp, text: string): Promise<void> {
  const { page } = app.person;
  const message = `add a note ${text}`;
  const card = await waitingAfter(page, message, 0);
  await exactEffect(app, card, message, text);
  await card.getByRole("button", { name: "Approve", exact: true }).click();
  const answer = await approvedOnce(app, message, text);
  await expect.poll(() => chat(page), { timeout: STEP_MS }).toContain(answer);
  await expect.poll(() => card.innerText(), { timeout: STEP_MS }).toContain("Approved by you");
}

/** Criterion 2: a second write, rejected in the chat, sends nothing: the notes API keeps no note
 * more, the tool's result fails as rejected, and the agent's answer, which carries that failure,
 * is in the chat. */
export async function rejected(app: NotesApp, text: string): Promise<void> {
  const { page } = app.person;
  const before = await notesIn(app.notes, app.notesKey);
  const message = `add a note ${text}`;
  const card = await waitingAfter(page, message, 1);
  await exactEffect(app, card, message, text);
  await card.getByRole("button", { name: "Reject", exact: true }).click();
  const answer = await rejectedUnsent(app, message, before);
  await expect.poll(() => chat(page), { timeout: STEP_MS }).toContain(answer);
  await expect.poll(() => card.innerText(), { timeout: STEP_MS }).toContain("Nothing was sent.");
}
