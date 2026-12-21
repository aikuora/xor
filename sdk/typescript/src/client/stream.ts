// A session's stream as an app reads it: each live piece of text with the session step whose
// attempt wrote it, and each durable event once, in order, however often the connection came back.

import type { LiveText, SessionEvent } from "../generated/platform.ts";
import { UnexpectedAnswer } from "./errors.ts";

/**
 * What a session's stream carries: a live piece of an answer's text, never stored, or a durable
 * event. A piece belongs to its `session_step`'s attempt: once an `attempt_dropped` event names
 * that session step, the app drops the pieces it showed for it.
 */
export type Streamed =
  | { readonly type: "text"; readonly piece: LiveText }
  | { readonly type: "event"; readonly event: SessionEvent };

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

/** What one frame's data says: a durable event when it has a sequence, else a live piece. */
function frame(data: string): Streamed | undefined {
  let read: unknown;
  try {
    read = JSON.parse(data);
  } catch {
    throw new UnexpectedAnswer("the stream sent a frame that is not JSON");
  }
  if (!isObject(read)) {
    throw new UnexpectedAnswer("the stream sent a frame that is not an object");
  }
  if (typeof read.seq === "number" && isObject(read.event) && typeof read.event.type === "string") {
    return { type: "event", event: read as unknown as SessionEvent };
  }
  if (typeof read.session_step === "string" && typeof read.text === "string") {
    return { type: "text", piece: { session_step: read.session_step, text: read.text } };
  }
  return undefined;
}

/**
 * The frames of a stream that starts after the event `after`, read: a durable event at or before
 * the last one given is never given again, and a frame of a kind this client does not know is
 * left out.
 */
export async function* streamed(
  frames: AsyncIterable<string>,
  after: number,
): AsyncGenerator<Streamed, void, undefined> {
  let last = after;
  for await (const data of frames) {
    const read = frame(data);
    if (read?.type === "event") {
      if (read.event.seq <= last) {
        continue;
      }
      last = read.event.seq;
    }
    if (read !== undefined) {
      yield read;
    }
  }
}
