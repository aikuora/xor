// A session with an agent as an app holds it through the platform API's sessions: each message
// sent, and the session's stream read until the test saw what it waits for, every durable event
// kept once, by its sequence, with every live piece and the text of everything the stream gave.
import type { LiveText, SessionEvent } from "./generated/platform.ts";
import type { Client, Streamed } from "./sessions.ts";

/** How long a turn may take to reach what the test waits for, a lost model call's wait included. */
const TURN_MS = 5 * 60_000;

/** What a durable event says, by its type. */
export type Said = SessionEvent["event"];

/** Whether `item` is the durable event that ends a turn. */
export function ended(item: Streamed): boolean {
  return item.type === "event" && item.event.event.type === "turn_ended";
}

/** Whether `item` is a durable event of `type`. */
export function isA(item: Streamed, type: Said["type"]): boolean {
  return item.type === "event" && item.event.event.type === type;
}

export class Talk {
  readonly app: Client;
  readonly id: string;
  /** Every durable event the stream gave, in the order it gave them. */
  readonly events: SessionEvent[] = [];
  readonly pieces: LiveText[] = [];
  /** Everything the stream gave, as JSON, for the credential search. */
  readonly given: string[] = [];

  private constructor(app: Client, id: string) {
    this.app = app;
    this.id = id;
  }

  /** A new session with `agent`. */
  static async open(app: Client, agent: string): Promise<Talk> {
    return new Talk(app, await app.sessions.open(agent));
  }

  /** The sequence of the last durable event the stream gave, 0 before any. */
  get last(): number {
    return this.events.at(-1)?.seq ?? 0;
  }

  /** Sends `text`, which starts the session's next turn: its number. */
  async send(text: string): Promise<number> {
    await this.app.send(this.id, text);
    return (this.events.at(-1)?.turn ?? 0) + 1;
  }

  /** What the durable events of `turn` say, in order. */
  said(turn: number): Said[] {
    return this.events.filter((event) => event.turn === turn).map((event) => event.event);
  }

  /** The kinds of the durable events of `turn`, in order. */
  kinds(turn: number): string[] {
    return this.said(turn).map((said) => said.type);
  }

  /** The first durable event of `turn` of `type`, which must be there. */
  one<T extends Said["type"]>(turn: number, type: T): Extract<Said, { type: T }> {
    const found = this.said(turn).find(
      (said): said is Extract<Said, { type: T }> => said.type === type,
    );
    if (found === undefined) {
      const said = JSON.stringify(this.said(turn));
      throw new Error(`turn ${turn} of ${this.id} has no ${type}: ${said}`);
    }
    return found;
  }

  /**
   * Sends `text` once the stream is open, so no live piece of its answer is missed, then reads it
   * as `until` does: its turn's number. The stream starts at the last event seen, which comes at
   * once and says it is open; the session must have one.
   */
  async sendOnceOpen(
    text: string,
    done: (item: Streamed) => boolean | Promise<boolean>,
  ): Promise<number> {
    const turn = (this.events.at(-1)?.turn ?? 0) + 1;
    let sent = false;
    await this.until(async (item) => {
      if (sent) return done(item);
      sent = true;
      await this.app.send(this.id, text);
      return false;
    }, this.last - 1);
    return turn;
  }

  /**
   * Reads the stream from after the last durable event seen, or `after`, until `done` says so of
   * an item, awaiting it before the next; the stream reconnects itself whenever its connection
   * drops.
   */
  async until(
    done: (item: Streamed) => boolean | Promise<boolean>,
    after = this.last,
  ): Promise<void> {
    const reading = new AbortController();
    const timer = setTimeout(() => reading.abort(), TURN_MS);
    try {
      for await (const item of this.app.stream(this.id, after, { signal: reading.signal })) {
        this.keep(item);
        if (await done(item)) return;
      }
      throw new Error(`session ${this.id} gave nothing the test waited for in ${TURN_MS} ms`);
    } finally {
      clearTimeout(timer);
      reading.abort();
    }
  }

  private keep(item: Streamed): void {
    this.given.push(JSON.stringify(item));
    if (item.type === "text") this.pieces.push(item.piece);
    else if (item.event.seq > this.last) this.events.push(item.event);
  }
}
