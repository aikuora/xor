// The time the platform adds per tool call, with 50 calls at once in one project: 50 sessions
// each ask `list my notes`, a read, so no call waits for an approval, and the test model provider
// answers each unscripted, at once. For each call, the record and the run give the time from its
// model step's outcome to the run made, and from then to the run's call recorded, which `egress`
// does just before it opens the key and sends; the notes API gives when each list arrived, paired
// with the calls recorded in the order both happened, since every list is the same request.
// Together they span the model step's outcome to the call reaching the external system, the
// tool's own code up to its call included, which the platform does not add, so the sum is an upper
// bound of what it adds. The queue's wait of each run is from the run made to its start recorded,
// when a worker of `sandbox` took it. Run on demand with XOR_E2E_MEASURE=1, twice in a row: the
// first time once `sandbox`'s process of the project idled out, so it starts again and loads the
// project's kept compiled component, and the second at once after.
import { expect } from "vite-plus/test";

import { AGENT } from "./agents.ts";
import type { Agents } from "./agents.ts";
import { Talk, ended } from "./talk.ts";

/** How many calls run at once, as Quality attribute 9 sets them. */
const AT_ONCE = 50;

/** p50, p95 and the most of some milliseconds. */
export interface Spread {
  p50: number;
  p95: number;
  max: number;
}

/** The milliseconds at a percentile of `sorted`, by nearest rank. */
function percentile(sorted: number[], at: number): number {
  const rank = Math.max(1, Math.ceil((at / 100) * sorted.length));
  return Math.round(sorted[rank - 1] ?? Number.NaN);
}

export function spread(values: number[]): Spread {
  const sorted = [...values].sort((a, b) => a - b);
  return {
    p50: percentile(sorted, 50),
    p95: percentile(sorted, 95),
    max: percentile(sorted, 100),
  };
}

export interface Latency {
  calls: number;
  /** From the model step's outcome to the call reaching the notes API. */
  added: Spread;
  /** From the model step's outcome to the run made. */
  toRun: Spread;
  /** From the run made to its call recorded: taking the work, starting the tool, its code up to
   * its call, the call route and the record. */
  toRecorded: Spread;
  /** From the call recorded to the notes API receiving it: opening the key and sending. */
  toSent: Spread;
  /** Of the run made to its call recorded, `sandbox`'s own start of the tool: loading it from
   * its kept compiled component or compiling it, or taking it from its cache, and instantiating
   * it. */
  startup: Spread;
  /** From the run made to its start recorded: the queue's wait. */
  queued: Spread;
}

/** One call, in milliseconds since the epoch, and its tool's start in `sandbox`. */
interface Timed {
  outcome: number;
  run: number;
  started: number;
  recorded: number;
  startup: number;
}

/** Each run's times, from conductor's database, oldest record first. */
async function timed(run: Agents, talks: Talk[]): Promise<Timed[]> {
  const sessions = talks.map((talk) => `'${talk.id}'`).join(", ");
  const rows = await run.stack.sql(
    "postgres",
    `SELECT coalesce(json_agg(json_build_object(
         'outcome', extract(epoch FROM o.recorded_at) * 1000,
         'run', extract(epoch FROM r.created_at) * 1000,
         'started', extract(epoch FROM s.recorded_at) * 1000,
         'recorded', extract(epoch FROM x.recorded_at) * 1000,
         'startup', r.startup_micros / 1000.0) ORDER BY x.recorded_at), '[]')
       FROM run r
       JOIN record_entry x ON x.project_id = r.project_id AND x.run_id = r.id
        AND x.kind = 'external_call'
       JOIN record_entry s ON s.project_id = r.project_id AND s.run_id = r.id
        AND s.kind = 'run.started'
       JOIN record_entry o ON o.project_id = r.project_id AND o.session_id = r.session_id
        AND o.kind = 'model_call.answered'
        AND o.session_step ~ ('^' || regexp_replace(r.session_step, '/c[0-9]+$', '') || '/[0-9]+$')
      WHERE r.project_id = '${run.api.project}' AND r.session_id IN (${sessions})`,
  );
  return JSON.parse(rows) as Timed[];
}

/** When the notes API received each list from `since` on, in order, in milliseconds. */
async function received(run: Agents, since: number): Promise<number[]> {
  const answer = await fetch(`${run.notes}/reads`, {
    headers: { authorization: `Bearer ${run.notesKey}` },
  });
  const reads = (await answer.json()) as string[];
  return reads.map((at) => Date.parse(at)).filter((at) => at >= since);
}

export async function measured(run: Agents): Promise<Latency> {
  const talks = await Promise.all(Array.from({ length: AT_ONCE }, () => Talk.open(run.app, AGENT)));
  await Promise.all(
    talks.map(async (talk) => {
      await talk.send("list my notes");
      await talk.until(ended);
      expect(talk.one(1, "tool_result")).toMatchObject({ state: "succeeded" });
    }),
  );
  const calls = await timed(run, talks);
  expect(calls).toHaveLength(AT_ONCE);
  const since = Math.floor(Math.min(...calls.map((call) => call.recorded)));
  const arrived = await received(run, since);
  expect(arrived).toHaveLength(AT_ONCE);
  const sent = calls.map((call, index) => (arrived[index] ?? Number.NaN) - call.recorded);
  return {
    calls: calls.length,
    added: spread(calls.map((call, index) => call.recorded - call.outcome + (sent[index] ?? 0))),
    toRun: spread(calls.map((call) => call.run - call.outcome)),
    toRecorded: spread(calls.map((call) => call.recorded - call.run)),
    toSent: spread(sent),
    startup: spread(calls.map((call) => call.startup)),
    queued: spread(calls.map((call) => call.started - call.run)),
  };
}
