// The usage the operation API answers for the project over the flow, reconciled with the record in
// conductor's database: each meter and kind's total, and each person's, the same with 0 difference
// as the usage rows written with the record's entries; and the executions counted from the runs
// and the record themselves, each tool call's run and each external call once, for the person who
// asked.
import { expect } from "vite-plus/test";

import type { Stack } from "../../../../services/conductor/tests/e2e/stack.ts";

/** The record's entries of a run's start and of how each of its attempts or the run ended. */
const RUN_ENTRIES = "('run.started', 'run.waiting', 'run.finished')";

/** How far the period asked for reaches past the flow on each side, so the clock of Docker's
 * machine, which the database's is, never leaves a row of the flow out. */
const MARGIN_MS = 60_000;

/** Who a total is of: everyone, one person who asked, by their id, or no one the platform knew. */
const EVERYONE = "everyone";
const UNKNOWN = "no one known";

/** One total of a meter and kind over the period, of `who`. */
export interface Total {
  meter: string;
  kind: string;
  who: string;
  quantity: number;
}

export interface Metered {
  stack: Stack;
  /** The platform's address, and the operator's credential its operation API takes. */
  platform: string;
  operator: string;
  project: string;
}

/** A value of `object` by its name. */
function member(object: unknown, name: string): unknown {
  return typeof object === "object" && object !== null ? Reflect.get(object, name) : undefined;
}

/** The totals the operation API answers, each meter and kind's and each person's within it. */
function totalsOf(answer: unknown): Total[] {
  const totals = member(answer, "totals");
  if (!Array.isArray(totals)) throw new Error(`the usage route answered ${JSON.stringify(answer)}`);
  return totals.flatMap((total: unknown) => {
    const meter = String(member(total, "meter"));
    const kind = String(member(total, "kind"));
    const people = member(total, "people");
    const each = Array.isArray(people) ? people : [];
    return [
      { meter, kind, who: EVERYONE, quantity: Number(member(total, "quantity")) },
      ...each.map((one: unknown) => {
        const person = member(one, "person_id");
        const who = typeof person === "string" ? person : UNKNOWN;
        return { meter, kind, who, quantity: Number(member(one, "quantity")) };
      }),
    ];
  });
}

/** `totals` in one order, so two lists compare as sets. */
function ordered(totals: Total[]): Total[] {
  const key = (total: Total) => `${total.meter} ${total.kind} ${total.who}`;
  return [...totals].sort((left, right) => key(left).localeCompare(key(right)));
}

/** What the operation API answers for the project from `from` to `to`. */
async function answered(on: Metered, from: Date, to: Date): Promise<Total[]> {
  const period = new URLSearchParams({ from: from.toISOString(), to: to.toISOString() });
  const answer = await fetch(`${on.platform}/v1/projects/${on.project}/usage?${period}`, {
    headers: { authorization: `Bearer ${on.operator}` },
  });
  expect(answer.status).toBe(200);
  return totalsOf(await answer.json());
}

/** SQL in conductor's database for `on`'s project. */
function sql(on: Metered, statement: string): Promise<string> {
  return on.stack.sql("postgres", statement.replaceAll("$project", `'${on.project}'`));
}

/** The record's totals: the usage rows each record entry of the project was written with, summed
 * per meter and kind, and per person who asked within it. */
async function recorded(on: Metered): Promise<Total[]> {
  const rows = await sql(
    on,
    `SELECT coalesce(json_agg(json_build_object('meter', meter, 'kind', kind, 'who', who,
         'quantity', quantity)), '[]')
     FROM (SELECT u.meter, u.kind, sum(u.quantity) AS quantity,
                  CASE WHEN GROUPING(u.person_id) = 1 THEN '${EVERYONE}'
                       ELSE coalesce(u.person_id::text, '${UNKNOWN}') END AS who
           FROM usage u JOIN record_entry e ON e.project_id = u.project_id AND e.id = u.entry_id
           WHERE u.project_id = $project
           GROUP BY GROUPING SETS ((u.meter, u.kind), (u.meter, u.kind, u.person_id))) AS totals`,
  );
  return JSON.parse(rows) as Total[];
}

/** The executions the runs and the record themselves hold, per person who asked: each tool call,
 * whose run every call made, and each external call recorded before it left. */
async function executions(on: Metered): Promise<Total[]> {
  const rows = await sql(
    on,
    `SELECT coalesce(json_agg(json_build_object('meter', 'executions', 'kind', kind,
         'who', coalesce(person, '${UNKNOWN}'), 'quantity', quantity)), '[]')
     FROM (SELECT 'tool_call' AS kind, person_id::text AS person, count(*) AS quantity FROM run
           WHERE project_id = $project GROUP BY person_id
           UNION ALL
           SELECT 'external_call', r.person_id::text, count(*) FROM record_entry e
             JOIN run r ON r.project_id = e.project_id AND r.id = e.run_id
           WHERE e.project_id = $project AND e.kind = 'external_call'
           GROUP BY r.person_id) AS counted`,
  );
  return JSON.parse(rows) as Total[];
}

/** Metering attacks 1, 5 and 6, over the three meters: the usage the operation API answers for
 * the project, from before the flow to now, is the record's with 0 difference, per meter and kind
 * and per person who asked; no usage row lacks its entry or names another person than its run's or
 * its session's; every run started, each tool call and external call is counted once, and each
 * attempt of a run has its compute row, the only ones there are. */
export async function reconciled(on: Metered, since: Date): Promise<void> {
  const record = await recorded(on);
  expect(record.map((total) => total.meter)).toEqual(
    expect.arrayContaining(["model_tokens", "executions", "compute"]),
  );
  const from = new Date(since.getTime() - MARGIN_MS);
  const to = new Date(Date.now() + MARGIN_MS);
  expect(ordered(await answered(on, from, to))).toEqual(ordered(record));
  const queued = await sql(
    on,
    "SELECT count(*) FROM run WHERE project_id = $project AND state = 'queued'",
  );
  expect(queued).toBe("0");
  const counted = await executions(on);
  expect(
    ordered(record.filter((total) => total.meter === "executions" && total.who !== EVERYONE)),
  ).toEqual(ordered(counted));
  const strays = await sql(
    on,
    `SELECT count(*) FROM usage u LEFT JOIN record_entry e
       ON e.project_id = u.project_id AND e.id = u.entry_id
     LEFT JOIN run r ON r.project_id = e.project_id AND r.id = e.run_id
     LEFT JOIN session s ON s.project_id = e.project_id AND s.id = e.session_id
     WHERE u.project_id = $project
       AND (e.id IS NULL OR u.person_id IS DISTINCT FROM coalesce(r.person_id, s.person_id))`,
  );
  expect(strays).toBe("0");
  expect(await attemptsMetered(on)).toEqual({
    attempts: expect.any(Number),
    unmetered: [],
    other: 0,
  });
}

/** The run attempts the record holds; each of them with no compute row, told by its kind, its
 * outcome and its run, with the time that run's attempts spent in `sandbox`; and the compute rows
 * metered against an entry that is no attempt. An attempt's entry is the run's `run.waiting`, or
 * its `run.finished` unless the run ended with no attempt: failed by a revocation while it
 * waited, or rejected or expired once its attempt had ended at its wait, `sandbox` running none
 * of these. */
async function attemptsMetered(
  on: Metered,
): Promise<{ attempts: number; unmetered: string[]; other: number }> {
  const counted = await sql(
    on,
    `WITH entry AS (
       SELECT e.id, e.run_id, e.kind, e.outcome, e.revocation_id,
         lag(e.kind) OVER (PARTITION BY e.run_id ORDER BY e.recorded_at, e.id) AS before
       FROM record_entry e WHERE e.project_id = $project AND e.kind IN ${RUN_ENTRIES}),
     attempt AS (
       SELECT entry.*, EXISTS (SELECT 1 FROM usage u WHERE u.project_id = $project
           AND u.entry_id = entry.id AND u.meter = 'compute') AS metered
       FROM entry WHERE kind = 'run.waiting' OR (kind = 'run.finished' AND revocation_id IS NULL
         AND NOT coalesce(outcome IN ('rejected', 'expired') AND before = 'run.waiting', false)))
     SELECT json_build_object(
       'attempts', (SELECT count(*) FROM attempt),
       'unmetered', (SELECT coalesce(json_agg(a.kind || ' ' || coalesce(a.outcome, '-') || ' of '
           || r.tool || ' ' || r.id || ', its run ' || r.state || ' after ' || r.run_micros
           || ' µs in sandbox'), '[]')
         FROM attempt a LEFT JOIN run r ON r.project_id = $project AND r.id = a.run_id
         WHERE NOT a.metered),
       'other', (SELECT count(*) FROM usage u WHERE u.project_id = $project
         AND u.meter = 'compute' AND u.entry_id NOT IN (SELECT id FROM attempt)))`,
  );
  const metered = JSON.parse(counted) as { attempts: number; unmetered: string[]; other: number };
  expect(metered.attempts).toBeGreaterThan(0);
  return metered;
}
