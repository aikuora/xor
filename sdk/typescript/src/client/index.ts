// `@aikuora/xor/client`: what an app talks to a project's agents with, as the end user it signed
// in. It trades that person's ID token for a platform token and revokes it, asks for tool calls
// and reads and answers the approvals of their writes, opens a session with an agent, sends each
// message by an id it makes, so sending again never starts a second turn, and reads the session's
// stream, reconnecting after `Last-Event-ID` when the connection drops. Every call carries the
// platform token the app's source answers then. It uses only `fetch` and the web's streams.

import { openSession, sendMessage, streamSession } from "../generated/platform.ts";
import { approvals, toolCalls } from "./calls.ts";
import type { Approvals, ToolCalls } from "./calls.ts";
import { UnexpectedAnswer, refused } from "./errors.ts";
import { isCount, isFields } from "./events.ts";
import type { TokenSource } from "./fetch.ts";
import { isUuid, uuid } from "./ids.ts";
import { streamed } from "./stream.ts";
import type { Streamed } from "./stream.ts";

export { approvalFrom } from "./calls.ts";
export type { Approvals, ToolCalls } from "./calls.ts";
export { eventFrom } from "./events.ts";
export {
  AnswerRefused,
  PlatformError,
  TURN_UNDER_WAY,
  TokenRefused,
  TurnUnderWay,
  UnexpectedAnswer,
} from "./errors.ts";
export type { TokenError } from "./errors.ts";
export { ANSWER_LIMIT_BYTES } from "./fetch.ts";
export type { TokenSource } from "./fetch.ts";
export type { Streamed } from "./stream.ts";
export { exchange, revoke } from "./token.ts";
export type { App, ExchangeOptions, PlatformToken, RevokeOptions } from "./token.ts";
export type {
  Approval,
  ApprovalState,
  InterfaceTree,
  LiveText,
  SessionEvent,
  SessionEventKind,
  ToolCall,
  ToolCallAccepted,
  ToolCallRequestInput,
  ToolCallState,
  ToolFailure,
  TreeAction,
  TreeNode,
  TreeTravel,
} from "../generated/platform.ts";

/** How long the stream waits before it connects again after its connection dropped. */
export const RECONNECT_MS = 1000;

/** The platform to talk to and the project whose agents it reaches. */
export interface ClientOptions {
  /** The platform's address, such as `https://xor.acme.example`. */
  readonly platform: string;
  /** The project's id. */
  readonly project: string;
  /**
   * Answers the end user's current platform token. The client asks it before each call, each time
   * the stream connects again included, sends what it answers as `Authorization: Bearer`, and
   * neither keeps nor logs it.
   */
  readonly token: TokenSource;
  /** How long the stream waits before it connects again, `RECONNECT_MS` by default. */
  readonly reconnectMs?: number;
}

/** A message the session kept: the id it was sent with and the sequence of its event. */
export interface Sent {
  readonly id: string;
  readonly seq: number;
}

/** What may stop a stream: aborting `signal` ends it, as does leaving the loop that reads it. */
export interface StreamOptions {
  readonly signal?: AbortSignal;
}

/** A project's agents, tool calls and approvals, reached through the platform API's routes. */
export interface Client {
  readonly toolCalls: ToolCalls;
  readonly approvals: Approvals;
  readonly sessions: {
    /** Opens a session with an agent the project's newest version declares; its id. */
    open(agent: string): Promise<string>;
  };
  /**
   * Sends a message, which starts the session's next turn. Without `id`, it makes one, a UUID;
   * sending again with the id it answered gets the same sequence, never a second turn, while a
   * new message during a turn is refused with `TurnUnderWay`.
   */
  send(session: string, text: string, id?: string): Promise<Sent>;
  /**
   * The session's stream from after the event `after`, 0 by default: live pieces of text as the
   * model writes them, and each durable event once, in order, even across reconnections.
   */
  stream(session: string, after?: number, options?: StreamOptions): AsyncIterable<Streamed>;
}

/** A client of `options.project` on `options.platform`. */
export function client(options: ClientOptions): Client {
  const { platform, token } = options;
  const project = uuid(options.project, "the project's id");
  const reconnectMs = options.reconnectMs ?? RECONNECT_MS;
  const open = async (agent: string): Promise<string> => {
    const answer = await openSession(project, { agent }, { platform, token });
    if (answer.status !== 201) {
      throw refused(answer.status, answer.data);
    }
    const data: unknown = answer.data;
    if (!isFields(data) || typeof data.id !== "string" || !isUuid(data.id)) {
      throw new UnexpectedAnswer("the platform answered a session without its id");
    }
    return data.id;
  };
  const send = async (session: string, text: string, id?: string): Promise<Sent> => {
    const message = { id: uuid(id ?? crypto.randomUUID(), "a message's id"), text };
    const path = uuid(session, "the session's id");
    const answer = await sendMessage(project, path, message, { platform, token });
    if (answer.status !== 202) {
      throw refused(answer.status, answer.data);
    }
    const data: unknown = answer.data;
    if (!isFields(data) || !isCount(data.seq)) {
      throw new UnexpectedAnswer("the platform answered a message without its sequence");
    }
    return { id: message.id, seq: data.seq };
  };
  async function* stream(
    session: string,
    after = 0,
    { signal }: StreamOptions = {},
  ): AsyncGenerator<Streamed, void, undefined> {
    if (!Number.isSafeInteger(after) || after < 0) {
      throw new TypeError(`a stream starts after a sequence, not after ${after}`);
    }
    const path = uuid(session, "the session's id");
    const headers = { "Last-Event-ID": String(after) };
    const init = {
      platform,
      token,
      headers,
      retryDelay: reconnectMs,
      ...(signal ? { signal } : {}),
    };
    const answer = await streamSession(project, path, init);
    if (answer.status !== 200) {
      throw refused(answer.status, answer.data);
    }
    yield* streamed(answer.stream, after);
  }
  const reach = { platform, project, token };
  return {
    toolCalls: toolCalls(reach),
    approvals: approvals(reach),
    sessions: { open },
    send,
    stream,
  };
}
