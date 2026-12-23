// The operator following the engine's event feed: its stream kept open, connecting again after the
// last position it gave whenever its connection drops, as when conductor stops, each event kept
// with when it arrived on this machine's clock; cut when the test says, and resumed by another
// with `Last-Event-ID`; and its pages, the engine's by position or a project's by `seq`, read from
// the oldest event kept to the newest.
import { readEvents, readProjectEvents, streamEvents } from "./generated/events.ts";
import type { Event } from "./generated/events.ts";

/** How long the stream first waits before it connects again after its connection dropped, and
 * the most it waits between tries; how often a wait for an event looks again; and the most a page
 * holds. */
const RECONNECT_MS = 200;
const RECONNECT_MOST_MS = 2_000;
const LOOK_MS = 20;
const PAGE = 500;
/** How long an event may take to arrive once its entry was committed. */
const ARRIVAL_MS = 30_000;

/** An event of the stream, and when it arrived, in milliseconds since the epoch. */
export interface Arrived {
  readonly event: Event;
  readonly at: number;
}

/** Where the operator reads the feed: the platform, its credential, and where answers go. */
export interface Operator {
  readonly platform: string;
  readonly bearer: string;
  readonly kept: string[];
}

/** The operator's stream of the engine's events, from after `after`, or the oldest kept. */
export class Follower {
  readonly arrived: Arrived[] = [];
  private readonly reading = new AbortController();
  private readonly done: Promise<void>;
  private failed: unknown;

  private constructor(operator: Operator, after: string | undefined) {
    this.done = this.read(operator, after).catch((error: unknown) => {
      this.failed = error;
    });
  }

  /** The stream opened, from after `after` when given. */
  static open(operator: Operator, after?: string): Follower {
    return new Follower(operator, after);
  }

  private async read({ platform, bearer }: Operator, after: string | undefined): Promise<void> {
    const headers: Record<string, string> = after === undefined ? {} : { "Last-Event-ID": after };
    const answer = await streamEvents({
      platform,
      bearer,
      headers,
      retryDelay: RECONNECT_MS,
      maxRetryDelay: RECONNECT_MOST_MS,
      signal: this.reading.signal,
    });
    if (answer.status !== 200) throw new Error(`streamEvents answered ${answer.status}`);
    for await (const data of answer.stream) {
      this.arrived.push({ event: JSON.parse(data) as Event, at: Date.now() });
    }
  }

  /** The position of the last event the stream gave, if it gave one. */
  get last(): string | undefined {
    return this.arrived.at(-1)?.event.position;
  }

  /** Cuts the stream mid-way: what it gave until then. */
  async cut(): Promise<Arrived[]> {
    this.reading.abort();
    await this.done;
    return this.arrived;
  }

  /** The first event that `found` picks, once it arrived. */
  async until(found: (event: Event) => boolean, within = ARRIVAL_MS): Promise<Arrived> {
    const until = Date.now() + within;
    for (;;) {
      const arrived = this.arrived.find(({ event }) => found(event));
      if (arrived !== undefined) return arrived;
      if (this.failed !== undefined) throw new Error("the stream failed", { cause: this.failed });
      if (Date.now() > until) throw new Error(`no such event arrived within ${within} ms`);
      await new Promise((looked) => setTimeout(looked, LOOK_MS));
    }
  }
}

/** One page of the operator's events after `after`: the engine's, or `project`'s. */
async function page(operator: Operator, after: number | undefined, project?: string) {
  const params = after === undefined ? { limit: PAGE } : { after, limit: PAGE };
  const read =
    project === undefined
      ? await readEvents(params, operator)
      : await readProjectEvents(project, params, operator);
  if (read.status !== 200) throw new Error(`reading the events answered ${read.status}`);
  return read.data;
}

/** Every event the operator's pages hold, the engine's or `project`'s, oldest first. */
export async function paged(operator: Operator, project?: string): Promise<Event[]> {
  const events: Event[] = [];
  let after: number | undefined;
  for (;;) {
    const { events: read, next } = await page(operator, after, project);
    events.push(...read);
    if (read.length < PAGE) return events;
    after = Number(next);
  }
}
