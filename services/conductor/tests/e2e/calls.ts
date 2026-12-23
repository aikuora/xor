// What an end-to-end test asks of the platform API as the test app's end user, with the platform
// token the app answers at each call: tool calls, approvals and sessions' events; a console
// session read with a copied cookie and no token; and the notes API's notes.
import { setTimeout as pause } from "node:timers/promises";

import type { TokenSource } from "./sessions.ts";

/** How often a state is asked again, and for how long, before the test gives up on it. */
const POLL_MS = 250;
const CALL_LIMIT_MS = 120_000;

/** The states a tool call ends in. */
const ENDED = new Set(["succeeded", "failed", "rejected", "expired", "diverged"]);

/** `value`'s field `name`, when it is a JSON object. */
function fieldOf(value: unknown, name: string): unknown {
  return typeof value === "object" && value !== null ? Reflect.get(value, name) : undefined;
}

/** The id of the action node of `tree`'s effect that answers with `action`, if it has one. */
export function actionNode(tree: unknown, action: "approve" | "reject"): string | undefined {
  const children = fieldOf(fieldOf(tree, "root"), "children");
  if (!Array.isArray(children)) return undefined;
  const node: unknown = children.find(
    (child: unknown) => fieldOf(child, "kind") === "action" && fieldOf(child, "action") === action,
  );
  const id = fieldOf(node, "id");
  return typeof id === "string" ? id : undefined;
}

/** The id of the action node of `tree`'s effect that approves, if it has one. */
export function approveNode(tree: unknown): string | undefined {
  return actionNode(tree, "approve");
}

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
  /** The end user's current platform token, which every call but a console session's carries. */
  readonly token: TokenSource;
  /** Every answer the test was given, for the credential search. */
  readonly answers: string[] = [];

  constructor(address: string, project: string, token: TokenSource) {
    this.address = address;
    this.project = project;
    this.token = token;
  }

  /** `init` with the end user's current platform token as its bearer. */
  private async asEndUser(init: RequestInit): Promise<RequestInit> {
    const headers = new Headers(init.headers);
    headers.set("authorization", `Bearer ${await this.token()}`);
    return { ...init, headers };
  }

  private async ask(path: string, init: RequestInit = {}): Promise<Answer> {
    return this.kept(path, await this.asEndUser(init));
  }

  /** Sends `init` to the project's `path` as it is, keeping its answer. */
  private async kept(path: string, init: RequestInit): Promise<Answer> {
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

  /** Approves `approval` with the approve node of the tree the end user reads it in, naming that
   * tree's version; the read's answer when there is no such tree to answer. */
  async approve(approval: string): Promise<Answer> {
    const read = await this.ask(`/approvals/${approval}`);
    if (read.status !== 200) return read;
    const tree = field(read.body, "tree");
    const version = fieldOf(tree, "version");
    const node = approveNode(tree);
    if (typeof version !== "number" || node === undefined) return read;
    return this.answer(approval, version, node);
  }

  /** Answers `approval` with the node `node` of its tree's version `version`. */
  async answer(approval: string, version: number, node: string): Promise<Answer> {
    const body = JSON.stringify({ tree_version: version, node });
    const headers = { "content-type": "application/json" };
    return this.ask(`/approvals/${approval}/answer`, { method: "POST", headers, body });
  }

  /** Asks for a call of `add_note` with `note` as its text, approves its write once its run waits
   * for it, if it gets there, and waits it out: the call once it ended. */
  async called(note: string): Promise<{ id: string; state: string; body: string }> {
    const asked = await this.addNote(note);
    if (asked.status !== 202) throw new Error(`the tool call answered ${asked.status}`);
    const id = text(asked.body, "id");
    const approval = await this.waiting(id);
    const approved = approval === undefined ? undefined : await this.approve(approval);
    if (approved !== undefined && approved.status !== 200) {
      throw new Error(`the approval answered ${approved.status}`);
    }
    return { id, ...(await this.finished(id)) };
  }

  /** The approval the call's write waits for once its run reached it, or none when the call
   * ended without waiting. */
  async waiting(id: string): Promise<string | undefined> {
    const started = Date.now();
    while (Date.now() - started < CALL_LIMIT_MS) {
      const { body } = await this.ask(`/tool-calls/${id}`);
      const approval = field(body, "approval_id");
      if (typeof approval === "string") return approval;
      const state = text(body, "state");
      if (state !== "queued" && state !== "running") return undefined;
      await pause(POLL_MS);
    }
    throw new Error(`the tool call ${id} never waited`);
  }

  /** The call once it ended. */
  async finished(id: string): Promise<{ state: string; body: string }> {
    const started = Date.now();
    while (Date.now() - started < CALL_LIMIT_MS) {
      const { body } = await this.ask(`/tool-calls/${id}`);
      const state = text(body, "state");
      if (ENDED.has(state)) return { state, body };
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
      // Trading a token reaches conductor too, so it may fail as the read does while it is down.
      const answer = await this.asEndUser({})
        .then((init) =>
          send(`${this.address}/v1/projects/${this.project}/sessions/${session}`, init),
        )
        .catch(() => undefined);
      if (answer?.status === 200) return text(answer.body, "state");
      await pause(POLL_MS);
    }
    throw new Error("the platform API did not answer again");
  }

  /** The status the console's session route answers a request that carries `cookie`, as a copy
   * would, and no token. */
  async sessionWith(cookie: string): Promise<number> {
    const headers = { cookie: `__Host-xor_session=${cookie}` };
    return (await this.kept("/session", { headers })).status;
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
  /** When the notes API received it. */
  receivedAt: string;
}

/** Every note the notes API keeps, read with `key`. */
export async function notesIn(address: string, key: string): Promise<Note[]> {
  const answer = await send(`${address}/notes`, { headers: { authorization: `Bearer ${key}` } });
  const notes: unknown = JSON.parse(answer.body);
  if (!Array.isArray(notes)) throw new Error(`the notes API answered ${answer.body}`);
  return notes.map((each: unknown) => {
    const kept = JSON.stringify(each);
    return { text: text(kept, "text"), receivedAt: text(kept, "received_at") };
  });
}

/** The notes the notes API keeps with `text`, read with `key`. */
export async function notesWith(address: string, key: string, note: string): Promise<Note[]> {
  return (await notesIn(address, key)).filter((each) => each.text === note);
}
