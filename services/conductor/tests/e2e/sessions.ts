// A project's agent sessions as an app reaches them, as the end user it signed in, through the
// platform API's generated client: a session opened with an agent, each message sent by an id the
// app makes, so sending again never starts a second turn, and the session's stream read from after
// an event, connecting again after `Last-Event-ID` when its connection drops, each live piece of
// text given as it comes and each durable event once, in order.
import { openSession, sendMessage, streamSession } from "./generated/platform.ts";
import type { LiveText, SessionEvent } from "./generated/platform.ts";

/** How long the stream waits before it connects again after its connection dropped. */
const RECONNECT_MS = 1000;

/** What answers the end user's current platform token, asked before each request. */
export type TokenSource = () => string | Promise<string>;

/** What a session's stream carries: a live piece of an answer's text, never stored, or a durable
 * event. */
export type Streamed =
  | { readonly type: "text"; readonly piece: LiveText }
  | { readonly type: "event"; readonly event: SessionEvent };

/** The platform to talk to, the project whose agents it reaches, and the end user's token. */
export interface ClientOptions {
  readonly platform: string;
  readonly project: string;
  readonly token: TokenSource;
  readonly reconnectMs?: number;
}

/** What may stop a stream: aborting `signal` ends it. */
export interface StreamOptions {
  readonly signal?: AbortSignal;
}

/** A project's agent sessions. */
export interface Client {
  readonly sessions: { open(agent: string): Promise<string> };
  send(session: string, text: string, id?: string): Promise<{ id: string; seq: number }>;
  stream(session: string, after?: number, options?: StreamOptions): AsyncIterable<Streamed>;
}

/** What one frame's data says: a durable event when it has a sequence, else a live piece. */
function frame(data: string): Streamed {
  const read: unknown = JSON.parse(data);
  if (typeof read === "object" && read !== null && Object.hasOwn(read, "seq")) {
    return { type: "event", event: read as SessionEvent };
  }
  return { type: "text", piece: read as LiveText };
}

/** The frames of a stream that starts after the event `after`: a durable event at or before the
 * last one given is never given again. */
async function* streamed(frames: AsyncIterable<string>, after: number): AsyncGenerator<Streamed> {
  let last = after;
  for await (const data of frames) {
    const read = frame(data);
    if (read.type === "event") {
      if (read.event.seq <= last) continue;
      last = read.event.seq;
    }
    yield read;
  }
}

/** A client of `options.project`'s sessions on `options.platform`. */
export function client(options: ClientOptions): Client {
  const { platform, project } = options;
  const as = { platform, bearer: options.token };
  const open = async (agent: string): Promise<string> => {
    const answer = await openSession(project, { agent }, as);
    if (answer.status !== 201) throw new Error(`openSession answered ${answer.status}`);
    return answer.data.id;
  };
  const send = async (session: string, text: string, id = crypto.randomUUID()) => {
    const answer = await sendMessage(project, session, { id, text }, as);
    if (answer.status !== 202) throw new Error(`sendMessage answered ${answer.status}`);
    return { id, seq: answer.data.seq };
  };
  async function* stream(session: string, after = 0, { signal }: StreamOptions = {}) {
    const headers = { "Last-Event-ID": String(after) };
    const retryDelay = options.reconnectMs ?? RECONNECT_MS;
    const answer = await streamSession(project, session, { ...as, headers, retryDelay, signal });
    if (answer.status !== 200) throw new Error(`streamSession answered ${answer.status}`);
    yield* streamed(answer.stream, after);
  }
  return { sessions: { open }, send, stream };
}
