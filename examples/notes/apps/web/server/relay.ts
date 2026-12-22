// The session's stream relayed to the browser as server-sent events. The browser's `EventSource`
// reaches this server with the app's cookie, since it cannot send a bearer header; this server
// reads the platform's stream with the person's platform token, and writes each live piece and each
// durable event on, a durable event with its sequence as the frame's id, so the browser's
// `EventSource` connects again after the last one it got.
import { once } from "node:events";
import type { ServerResponse } from "node:http";

import type { Streamed } from "@aikuora/xor/client";

import { SECURITY_HEADERS } from "./http.ts";

/** The frame `streamed` is on the browser's stream: its JSON on one line, with its id if durable. */
export function frameOf(streamed: Streamed): string {
  const data = `data: ${JSON.stringify(streamed)}\n\n`;
  return streamed.type === "event" ? `id: ${streamed.event.seq}\n${data}` : data;
}

/** The event the browser's `Last-Event-ID` names, 0 when it names none or no sequence. */
export function afterOf(header: string | string[] | undefined): number {
  const text = typeof header === "string" ? header.trim() : "";
  const after = Number(text);
  return text !== "" && Number.isSafeInteger(after) && after >= 0 ? after : 0;
}

/** Opens the browser's stream. */
export function opened(response: ServerResponse): void {
  response.writeHead(200, {
    ...SECURITY_HEADERS,
    "content-type": "text/event-stream; charset=utf-8",
    "cache-control": "no-store",
  });
  response.flushHeaders();
}

/**
 * Writes every frame of `stream` to the browser's open stream, waiting while the browser is
 * slower than the platform, and ends it once `stream` ends or `signal` aborts, as when the browser
 * leaves; it throws what `stream` throws.
 */
export async function relay(
  stream: AsyncIterable<Streamed>,
  response: ServerResponse,
  signal: AbortSignal,
): Promise<void> {
  try {
    for await (const streamed of stream) {
      if (!response.write(frameOf(streamed))) await once(response, "drain", { signal });
    }
  } finally {
    response.end();
  }
}
