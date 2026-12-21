// What console's end-to-end test asks outside the browser: tool calls and sessions' events through
// the platform API, which has no identity yet, a session read with a copied cookie, and the notes
// API's notes.
import { setTimeout as pause } from "node:timers/promises";

/** How often a state is asked again, and for how long, before the test gives up on it. */
const POLL_MS = 250;
const CALL_LIMIT_MS = 120_000;

export interface Answer {
  status: number;
  body: string;
}

async function send(url: string, init: RequestInit = {}): Promise<Answer> {
  const response = await fetch(url, init);
  return { status: response.status, body: await response.text() };
}

function field(body: string, name: string): unknown {
  const parsed: unknown = JSON.parse(body);
  return typeof parsed === "object" && parsed !== null ? Reflect.get(parsed, name) : undefined;
}

/** A field of a JSON answer that must be a string. */
export function text(body: string, name: string): string {
  const value = field(body, name);
  if (typeof value !== "string") throw new Error(`no ${name} in ${body}`);
  return value;
}

export class Platform {
  readonly address: string;
  readonly project: string;
  /** Every answer the test was given, for the credential search. */
  readonly answers: string[] = [];

  constructor(address: string, project: string) {
    this.address = address;
    this.project = project;
  }

  private async ask(path: string, init: RequestInit = {}): Promise<Answer> {
    const answer = await send(`${this.address}/v1/projects/${this.project}${path}`, init);
    this.answers.push(answer.body);
    return answer;
  }

  /** Asks for a call of `add_note` with `note` as its text. */
  async addNote(note: string): Promise<Answer> {
    const body = JSON.stringify({ tool: "add_note", input: { text: note } });
    const headers = { "content-type": "application/json" };
    return this.ask("/tool-calls", { method: "POST", headers, body });
  }

  async approve(approval: string): Promise<Answer> {
    return this.ask(`/approvals/${approval}/approve`, { method: "POST" });
  }

  /** The call once it succeeded or failed. */
  async finished(id: string): Promise<{ state: string; body: string }> {
    const started = Date.now();
    while (Date.now() - started < CALL_LIMIT_MS) {
      const { body } = await this.ask(`/tool-calls/${id}`);
      const state = text(body, "state");
      if (state === "succeeded" || state === "failed") return { state, body };
      await pause(POLL_MS);
    }
    throw new Error(`the tool call ${id} did not finish`);
  }

  /** The durable events of an agent's session after the event `after`, in order. */
  async events(session: string, after: number): Promise<unknown[]> {
    const { status, body } = await this.ask(`/sessions/${session}/events?after=${after}&limit=500`);
    const events = field(body, "events");
    if (status !== 200 || !Array.isArray(events)) throw new Error(`no events: ${body}`);
    return events;
  }

  /** Once the platform API answers again, as after `conductor` started: the session's state. */
  async upAgain(session: string): Promise<string> {
    const started = Date.now();
    while (Date.now() - started < CALL_LIMIT_MS) {
      const answer = await send(
        `${this.address}/v1/projects/${this.project}/sessions/${session}`,
      ).catch(() => undefined);
      if (answer?.status === 200) return text(answer.body, "state");
      await pause(POLL_MS);
    }
    throw new Error("the platform API did not answer again");
  }

  /** The status the session route answers a request that carries `cookie`, as a copy would. */
  async sessionWith(cookie: string): Promise<number> {
    const headers = { cookie: `__Host-xor_session=${cookie}` };
    return (await this.ask("/session", { headers })).status;
  }

  /** Asks the session route with `cookie` until it refuses it, within `limitMs`. */
  async refusedOnceExpired(cookie: string, limitMs: number): Promise<number> {
    const started = Date.now();
    while (Date.now() - started < limitMs) {
      const status = await this.sessionWith(cookie);
      if (status !== 200) return status;
      await pause(POLL_MS);
    }
    throw new Error("the session never expired");
  }
}

export interface Note {
  text: string;
  key: string;
}

/** The notes the notes API keeps with `text`, read with `key`. */
export async function notesWith(address: string, key: string, note: string): Promise<Note[]> {
  const answer = await send(`${address}/notes`, { headers: { authorization: `Bearer ${key}` } });
  const notes: unknown = JSON.parse(answer.body);
  if (!Array.isArray(notes)) throw new Error(`the notes API answered ${answer.body}`);
  return notes.flatMap((each: unknown) => {
    const kept = JSON.stringify(each);
    return text(kept, "text") === note ? [{ text: note, key: text(kept, "key") }] : [];
  });
}
