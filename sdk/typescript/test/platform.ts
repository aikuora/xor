// A stand-in platform that answers as the platform API's session routes do, on a free port, and
// how the session client's tests write its frames and read what the client gave.

import { createServer } from "node:http";
import type { IncomingMessage, ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";

import { client } from "../src/client/index.ts";
import type { Client, Streamed, TokenSource } from "../src/client/index.ts";

export const PROJECT = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
/** The platform token the stand-in's clients carry unless a test gives its own source. */
export const TOKEN = "eyJ.platform-token.sig";
export const SESSION = "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f";
export const SESSIONS = `/v1/projects/${PROJECT}/sessions`;
export const STREAM = `${SESSIONS}/${SESSION}/stream`;

type Handler = (request: IncomingMessage, response: ServerResponse, body: string) => void;

const servers: { close(): void; closeAllConnections(): void }[] = [];

/** Closes every stand-in platform a test started, each test's connections with it. */
export function closePlatforms(): void {
  for (const server of servers.splice(0)) {
    server.closeAllConnections();
    server.close();
  }
}

/** A stand-in platform on a free port, answering each request with `handler`. */
export async function platform(handler: Handler): Promise<string> {
  const server = createServer((request, response) => {
    let body = "";
    request.on("data", (chunk: Buffer) => (body += chunk.toString()));
    request.on("end", () => handler(request, response, body));
  });
  servers.push(server);
  await new Promise<void>((listening) => server.listen(0, "127.0.0.1", listening));
  const { port } = server.address() as AddressInfo;
  return `http://127.0.0.1:${port}`;
}

export function json(response: ServerResponse, status: number, body: unknown): void {
  response.writeHead(status, { "content-type": "application/json" });
  response.end(JSON.stringify(body));
}

export function connect(address: string, token: TokenSource = () => TOKEN): Client {
  return client({ platform: address, project: PROJECT, token, reconnectMs: 0 });
}

/** A durable event's frame, as the stream writes it. */
export function kept(seq: number, event: Record<string, unknown>): string {
  const data = JSON.stringify({ seq, turn: 1, at: "2026-12-21T10:00:00Z", event });
  return `id: ${seq}\ndata: ${data}\n\n`;
}

/** A live piece's frame, as the stream writes it. */
export function piece(step: string, text: string): string {
  return `event: text\ndata: ${JSON.stringify({ session_step: step, text })}\n\n`;
}

export function streaming(response: ServerResponse): void {
  response.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-store" });
}

/** The first `count` things the stream gives, after which the client leaves it. */
export async function first(stream: AsyncIterable<Streamed>, count: number): Promise<Streamed[]> {
  const read: Streamed[] = [];
  for await (const each of stream) {
    read.push(each);
    if (read.length === count) {
      break;
    }
  }
  return read;
}

/** What a stream gave, short: `text <step> <text>` or `<seq> <type>`. */
export function shown(read: Streamed[]): string[] {
  return read.map((each) =>
    each.type === "text"
      ? `text ${each.piece.session_step} ${each.piece.text}`
      : `${each.event.seq} ${each.event.event.type}`,
  );
}
