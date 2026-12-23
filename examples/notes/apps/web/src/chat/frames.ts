// A frame of the app server's relay of the session's stream, read: a live piece of the answer, or
// a durable event, each rebuilt from the fields checked, the event as the SDK's client reads the
// platform's stream, a tool waiting with the whole tree its approval is shown in; anything else is
// left out, so the chat never draws a frame it misread.
import { eventFrom } from "@aikuora/xor/client";
import type { Streamed } from "@aikuora/xor/client";

type Fields = Record<string, unknown>;

function isFields(value: unknown): value is Fields {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function pieceOf(fields: Fields): Streamed | undefined {
  const { session_step, text } = fields;
  return typeof session_step === "string" && typeof text === "string"
    ? { type: "text", piece: { session_step, text } }
    : undefined;
}

/** What the frame's `data` says, when it is a piece or a durable event. */
export function streamedOf(data: string): Streamed | undefined {
  let read: unknown;
  try {
    read = JSON.parse(data);
  } catch {
    return undefined;
  }
  if (!isFields(read)) return undefined;
  if (read.type === "text" && isFields(read.piece)) return pieceOf(read.piece);
  const event = read.type === "event" ? eventFrom(read.event) : undefined;
  return event === undefined ? undefined : { type: "event", event };
}
