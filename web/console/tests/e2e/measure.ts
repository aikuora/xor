// What console's end-to-end test measures on demand, with XOR_E2E_MEASURE=1, beside the time the
// platform adds per tool call a session's model asks for (`latency.ts`):
// - the time a token exchange takes, from the test app sending the provider's ID token with its
//   secret to holding the platform token, conductor's round trip to egress for the key set
//   included;
// - the time the platform adds to a write the app asks for, 50 at once, once with `sandbox`'s
//   process of the project gone before each part and once at once after: from the app's request
//   to the write's step saved, and from the app's answer approving it to the call reaching the
//   notes API, each including the platform token's check, and the second the replay's start;
// - the time a project process spends compiling a component again when the runs of two versions
//   alternate across its restarts, since its folder keeps only the file it kept last: a deploy of
//   a copy of the example whose tool's words differ, then, each after the process idled out, a
//   read of the newer version and the replay of a write asked under the older one, twice. The
//   copy is outside the repository's workspace, which resolves the example's SDK, so it links the
//   repository's SDK itself.
// Times from the host's clock are moved to the clock of Docker's machine, which the database and
// the notes API share, by the offset that a read of the notes API with the shortest round trip
// gives.
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { performance } from "node:perf_hooks";

import { expect } from "vite-plus/test";

import { AGENT } from "./agents.ts";
import type { Agents } from "./agents.ts";
import type { TestApp } from "./app.ts";
import { text } from "./calls.ts";
import { spread } from "./latency.ts";
import type { Spread } from "./latency.ts";
import { ROOT } from "../../../../services/conductor/tests/e2e/stack.ts";
import { Talk, ended } from "./talk.ts";
import type { Xor } from "./xor.ts";

/** How many exchanges are timed, one after another, so each is timed alone. */
const EXCHANGES = 50;
/** How many writes run at once, as Quality attribute 9 sets them. */
const AT_ONCE = 50;
/** How many reads of the notes API estimate the clocks' offset. */
const PROBES = 10;
/** How long `sandbox`'s process of the project may take to exit once its work ends: past its 30
 * seconds idle with a poll to spare. */
const IDLED_WITHIN = 90_000;
/** Where the copy of the example is made, and what it leaves out: what its install and its build
 * make. */
const SCRATCH = join(ROOT, "target", "e2e");
const MADE = /(^|\/)(node_modules|\.xor)(\/|$)/;
/** The example's tool whose words the newer version changes, those words, and theirs in it. */
const TOOL = join("tools", "add-note.ts");
const SAID = "the notes API answered";
const SAID_NEWER = "the notes API refused the note, answering";

/** The time of each of `EXCHANGES` exchanges the test app makes one after another, in
 * milliseconds. */
export async function exchanges(app: TestApp): Promise<Spread> {
  const times: number[] = [];
  for (let made = 0; made < EXCHANGES; made += 1) {
    const started = performance.now();
    await app.exchanged();
    times.push(performance.now() - started);
  }
  return spread(times);
}

/** How far ahead of the host's clock the clock of Docker's machine is, in milliseconds. */
async function offset(on: Agents): Promise<number> {
  const headers = { authorization: `Bearer ${on.notesKey}` };
  let best = { trip: Number.POSITIVE_INFINITY, ahead: 0 };
  for (let probe = 0; probe < PROBES; probe += 1) {
    const sent = Date.now();
    await (await fetch(`${on.notes}/notes`, { headers })).text();
    const back = Date.now();
    const reads = (await (await fetch(`${on.notes}/reads`, { headers })).json()) as string[];
    const at = Date.parse(reads.at(-1) ?? "");
    if (back - sent < best.trip) best = { trip: back - sent, ahead: at - (sent + back) / 2 };
  }
  return best.ahead;
}

/** The time the platform adds to a write the app asks for, in milliseconds. */
export interface Written {
  calls: number;
  /** Both parts together. */
  added: Spread;
  /** From the app's request to the write's step saved: the token's check, the run made and
   * started, and the tool's code up to its call. */
  toWaiting: Spread;
  /** From the app's answer to the call reaching the notes API: the token's check, the answer, the
   * run queued again, the replay's start and its code up to its call, the record and egress. */
  toSent: Spread;
  /** Of the replay, `sandbox`'s own start of the tool. */
  startup: Spread;
}

/** One write's times, on the clock of Docker's machine, in milliseconds since the epoch. */
interface Timed {
  asked: number;
  saved: number;
  answered: number;
  received: number;
  startup: number;
}

/** The step saved and the replay's start of each run, by run, from conductor's database. */
async function savedOf(on: Agents, runs: string[]): Promise<Map<string, [number, number]>> {
  const listed = runs.map((run) => `'${run}'`).join(", ");
  const rows = await on.stack.sql(
    "postgres",
    `SELECT coalesce(json_object_agg(r.id, json_build_array(extract(epoch FROM s.created_at) * 1000,
         r.startup_micros / 1000.0)), '{}')
     FROM run r JOIN step s ON s.project_id = r.project_id AND s.run_id = r.id AND s.sequence = 1
     WHERE r.project_id = '${on.api.project}' AND r.id IN (${listed})`,
  );
  return new Map(Object.entries(JSON.parse(rows) as Record<string, [number, number]>));
}

/** When the notes API received each note, by its text. */
async function receivedOf(on: Agents): Promise<Map<string, number>> {
  const headers = { authorization: `Bearer ${on.notesKey}` };
  const notes = (await (await fetch(`${on.notes}/notes`, { headers })).json()) as {
    text: string;
    received_at: string;
  }[];
  return new Map(notes.map((note) => [note.text, Date.parse(note.received_at)]));
}

/** Where each run of `ids` spent its time: its record's entries, each with when it was recorded
 * after the run's first, in milliseconds. */
async function timelines(on: Agents, ids: string[]): Promise<Map<string, string>> {
  const listed = ids.map((id) => `'${id}'`).join(", ");
  const rows = await on.stack.sql(
    "postgres",
    `SELECT coalesce(json_object_agg(run_id, line), '{}') FROM (
       SELECT e.run_id, string_agg(e.kind || ' +'
           || round(extract(epoch FROM e.recorded_at - first.at) * 1000) || 'ms', ', '
           ORDER BY e.recorded_at, e.id) AS line
       FROM record_entry e
       JOIN (SELECT run_id, min(recorded_at) AS at FROM record_entry
             WHERE project_id = '${on.api.project}' GROUP BY run_id) first
         ON first.run_id = e.run_id
       WHERE e.project_id = '${on.api.project}' AND e.run_id IN (${listed})
       GROUP BY e.run_id) AS lines`,
  );
  return new Map(Object.entries(JSON.parse(rows) as Record<string, string>));
}

/** `AT_ONCE` writes the app asks for at once, each approved at once once all wait; when `cold`,
 * each part once `sandbox`'s process of the project idled out. */
async function round(on: Agents, name: string, cold: boolean): Promise<Written> {
  const ahead = await offset(on);
  if (cold) await on.stack.idled(on.api.project, IDLED_WITHIN);
  const notes = Array.from({ length: AT_ONCE }, (_, index) => `${name} ${index} ${process.pid}`);
  const asked = await Promise.all(
    notes.map(async (note) => {
      const at = Date.now() + ahead;
      const answer = await on.api.addNote(note);
      expect(answer.status).toBe(202);
      return { at, id: text(answer.body, "id") };
    }),
  );
  const approvals = await Promise.all(asked.map(({ id }) => on.api.waiting(id)));
  if (cold) await on.stack.idled(on.api.project, IDLED_WITHIN);
  const answered = await Promise.all(
    approvals.map(async (approval) => {
      if (approval === undefined) throw new Error("a write never waited for its approval");
      const at = Date.now() + ahead;
      expect((await on.api.approve(approval)).status).toBe(200);
      return at;
    }),
  );
  const finished = await Promise.all(asked.map(({ id }) => on.api.finished(id)));
  const failed = asked
    .map(({ id }, index) => ({ id, body: finished[index]?.body ?? "" }))
    .filter(({ body }) => text(body, "state") !== "succeeded");
  if (failed.length > 0) {
    const where = await timelines(
      on,
      failed.map(({ id }) => id),
    );
    expect(failed.map(({ id, body }) => `${body} ${where.get(id) ?? ""}`)).toEqual([]);
  }
  const saved = await savedOf(
    on,
    asked.map(({ id }) => id),
  );
  const received = await receivedOf(on);
  const timed: Timed[] = asked.map(({ at, id }, index) => {
    const [step = Number.NaN, startup = Number.NaN] = saved.get(id) ?? [];
    const note = received.get(notes[index] ?? "") ?? Number.NaN;
    return { asked: at, saved: step, answered: answered[index] ?? 0, received: note, startup };
  });
  expect(timed.filter((call) => !Number.isFinite(call.saved + call.received))).toEqual([]);
  return {
    calls: timed.length,
    added: spread(timed.map((call) => call.saved - call.asked + call.received - call.answered)),
    toWaiting: spread(timed.map((call) => call.saved - call.asked)),
    toSent: spread(timed.map((call) => call.received - call.answered)),
    startup: spread(timed.map((call) => call.startup)),
  };
}

/** The time the platform adds to writes the app asks for, 50 at once, cold and then warm. */
export async function writes(on: Agents): Promise<{ cold: Written; warm: Written }> {
  const cold = await round(on, "cold write", true);
  const warm = await round(on, "warm write", false);
  return { cold, warm };
}

/** A copy of `example` in a new folder, which links the repository's SDK and installs the rest
 * from pnpm's store as the workspace does, asking the registry only for what the store lacks. */
async function copied(example: string): Promise<string> {
  await mkdir(SCRATCH, { recursive: true });
  const copy = await mkdtemp(join(SCRATCH, "notes-changed-"));
  await cp(example, copy, {
    recursive: true,
    filter: (source) => !MADE.test(source.slice(example.length)),
  });
  const manifest = join(copy, "package.json");
  const declared = JSON.parse(await readFile(manifest, "utf8")) as {
    dependencies: Record<string, string>;
  };
  declared.dependencies["@aikuora/xor"] = `link:${join(ROOT, "sdk", "typescript")}`;
  await writeFile(manifest, JSON.stringify(declared));
  await writeFile(join(copy, ".npmrc"), "prefer-offline=true\n");
  return copy;
}

/** Deploys a copy of the example whose tool's code says something else, its declarations the
 * same, as a new version of `project` that waits for no project admin. */
async function changedDeployed(xor: Xor, example: string, project: string): Promise<void> {
  const copy = await copied(example);
  try {
    const tool = join(copy, TOOL);
    const code = await readFile(tool, "utf8");
    expect(code).toContain(SAID);
    await writeFile(tool, code.replace(SAID, SAID_NEWER));
    expect(await xor.deploy(copy, project)).toContain("No change waits for a project admin.");
  } finally {
    await rm(copy, { recursive: true, force: true });
  }
}

/** A run's version and `sandbox`'s start of its tool, in milliseconds. */
async function startupOf(on: Agents, where: string): Promise<{ version: string; ms: number }> {
  const row = await on.stack.sql(
    "postgres",
    `SELECT json_build_object('version', version_id, 'ms', startup_micros / 1000.0) FROM run
     WHERE project_id = '${on.api.project}' AND ${where} ORDER BY created_at DESC LIMIT 1`,
  );
  return JSON.parse(row) as { version: string; ms: number };
}

/** A read of the project's newest version, through a session, once the process idled out. */
async function newerRead(on: Agents): Promise<{ version: string; ms: number }> {
  await on.stack.idled(on.api.project, IDLED_WITHIN);
  const talk = await Talk.open(on.app, AGENT);
  await talk.send("list my notes");
  await talk.until(ended);
  return startupOf(on, `session_id = '${talk.id}'`);
}

/** The replay of the write `id` asked under the older version, approved once the process idled
 * out. */
async function olderReplay(
  on: Agents,
  id: string,
  approval: string | undefined,
): Promise<{ version: string; ms: number }> {
  if (approval === undefined) throw new Error(`the write ${id} never waited for its approval`);
  await on.stack.idled(on.api.project, IDLED_WITHIN);
  expect((await on.api.approve(approval)).status).toBe(200);
  expect((await on.api.finished(id)).state).toBe("succeeded");
  return startupOf(on, `id = '${id}'`);
}

/** `sandbox`'s start of each run while the runs of two versions alternate across the process's
 * restarts, each compiling its component again, in milliseconds. */
export async function recompiles(on: Agents, xor: Xor, example: string): Promise<Spread> {
  const asked = await Promise.all(
    ["first", "second"].map((which) => on.api.addNote(`asked before a deploy, ${which}`)),
  );
  const ids = asked.map((answer) => text(answer.body, "id"));
  const approvals = await Promise.all(ids.map((id) => on.api.waiting(id)));
  await changedDeployed(xor, example, on.api.project);
  const runs = [];
  for (const [index, id] of ids.entries()) {
    runs.push(await newerRead(on), await olderReplay(on, id, approvals[index]));
  }
  const versions = runs.map((run) => run.version);
  expect(new Set(versions).size).toBe(2);
  expect(versions.filter((_, index) => index % 2 === 0)).toEqual([versions[0], versions[0]]);
  return spread(runs.map((run) => run.ms));
}
