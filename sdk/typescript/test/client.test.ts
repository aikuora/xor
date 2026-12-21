// The session client against a stand-in platform that answers as the platform API's session routes
// do: opening, sending by id, the stream's pieces and durable events, and its reconnection.

import { readdirSync, readFileSync } from "node:fs";
import { createServer } from "node:http";
import type { IncomingMessage, ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { fileURLToPath } from "node:url";

import { afterEach, describe, expect, test } from "vite-plus/test";

import { PlatformError, TurnUnderWay, client } from "../src/client/index.ts";
import type { Client, Streamed } from "../src/client/index.ts";

const PROJECT = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const SESSION = "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f";
const SESSIONS = `/v1/projects/${PROJECT}/sessions`;
const STREAM = `${SESSIONS}/${SESSION}/stream`;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

type Handler = (request: IncomingMessage, response: ServerResponse, body: string) => void;

const servers: { close(): void; closeAllConnections(): void }[] = [];

afterEach(() => {
  for (const server of servers.splice(0)) {
    server.closeAllConnections();
    server.close();
  }
});

/** A stand-in platform on a free port, answering each request with `handler`. */
async function platform(handler: Handler): Promise<string> {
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

function json(response: ServerResponse, status: number, body: unknown): void {
  response.writeHead(status, { "content-type": "application/json" });
  response.end(JSON.stringify(body));
}

function connect(address: string): Client {
  return client({ platform: address, project: PROJECT, reconnectMs: 0 });
}

/** A durable event's frame, as the stream writes it. */
function kept(seq: number, event: Record<string, unknown>): string {
  const data = JSON.stringify({ seq, turn: 1, at: "2026-12-21T10:00:00Z", event });
  return `id: ${seq}\ndata: ${data}\n\n`;
}

/** A live piece's frame, as the stream writes it. */
function piece(step: string, text: string): string {
  return `event: text\ndata: ${JSON.stringify({ session_step: step, text })}\n\n`;
}

function streaming(response: ServerResponse): void {
  response.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-store" });
}

/** The first `count` things the stream gives, after which the client leaves it. */
async function first(stream: AsyncIterable<Streamed>, count: number): Promise<Streamed[]> {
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
function shown(read: Streamed[]): string[] {
  return read.map((each) =>
    each.type === "text"
      ? `text ${each.piece.session_step} ${each.piece.text}`
      : `${each.event.seq} ${each.event.event.type}`,
  );
}

describe("sessions.open", () => {
  test("opens a session with an agent and answers its id", async () => {
    const asked: string[] = [];
    const address = await platform((request, response, body) => {
      asked.push(`${request.method} ${request.url} ${body} ${request.headers.authorization}`);
      json(response, 201, { id: SESSION });
    });
    expect(await connect(address).sessions.open("assistant")).toBe(SESSION);
    expect(asked).toEqual([`POST ${SESSIONS} {"agent":"assistant"} undefined`]);
  });

  test("an agent the newest version does not declare is the platform's refusal", async () => {
    const address = await platform((_, response) =>
      json(response, 404, { error: "no such agent" }),
    );
    const refusal = connect(address).sessions.open("ghost");
    await expect(refusal).rejects.toBeInstanceOf(PlatformError);
    await expect(refusal).rejects.toMatchObject({ status: 404, message: "no such agent" });
  });

  test("refuses a project id that is not a UUID before anything is sent", () => {
    expect(() => client({ platform: "http://127.0.0.1:1", project: "../x" })).toThrow(TypeError);
  });
});

describe("send", () => {
  /** The platform's messages: each id once, and any new id refused while a turn is under way. */
  async function messages(): Promise<{ address: string; ids: string[] }> {
    const kept = new Map<string, number>();
    const ids: string[] = [];
    const address = await platform((request, response, body) => {
      const { id } = JSON.parse(body) as { id: string };
      ids.push(id);
      const seq = kept.get(id);
      if (seq !== undefined) {
        json(response, 202, { seq });
      } else if (kept.size > 0) {
        json(response, 409, { error: "a turn is under way" });
      } else {
        kept.set(id, 1);
        json(response, 202, { seq: 1 });
      }
    });
    return { address, ids };
  }

  test("makes the message's id, so sending again with it gets the same answer", async () => {
    const { address, ids } = await messages();
    const session = connect(address);
    const sent = await session.send(SESSION, "Add a note that says hello.");
    expect(sent.id).toMatch(UUID);
    expect(sent.seq).toBe(1);
    expect(await session.send(SESSION, "Add a note that says hello.", sent.id)).toEqual(sent);
    expect(ids).toEqual([sent.id, sent.id]);
  });

  test("a new message while a turn is under way is a TurnUnderWay", async () => {
    const { address, ids } = await messages();
    const session = connect(address);
    await session.send(SESSION, "first");
    const second = session.send(SESSION, "second");
    await expect(second).rejects.toBeInstanceOf(TurnUnderWay);
    await expect(second).rejects.toMatchObject({ status: 409, message: "a turn is under way" });
    expect(new Set(ids).size).toBe(2);
  });

  test("refuses an id that is not a UUID before anything is sent", async () => {
    const session = connect("http://127.0.0.1:1");
    await expect(session.send(SESSION, "hi", "../x")).rejects.toBeInstanceOf(TypeError);
    await expect(session.send("../x", "hi")).rejects.toBeInstanceOf(TypeError);
  });
});

describe("stream", () => {
  test("gives the answer's pieces as they come, then the whole answer", async () => {
    const asked: string[] = [];
    const address = await platform((request, response) => {
      asked.push(`${request.url} after ${request.headers["last-event-id"]}`);
      streaming(response);
      response.write(kept(1, { type: "message", id: SESSION, text: "Hi." }));
      response.write(piece("t1/a1/1", "Hel"));
      response.write(": quiet\n\n");
      response.write(piece("t1/a1/1", "lo."));
      response.write(kept(2, { type: "answer", text: "Hello.", finish: "stop" }));
    });
    const read = await first(connect(address).stream(SESSION), 4);
    expect(shown(read)).toEqual(["1 message", "text t1/a1/1 Hel", "text t1/a1/1 lo.", "2 answer"]);
    expect(read[3]).toEqual({
      type: "event",
      event: {
        seq: 2,
        turn: 1,
        at: "2026-12-21T10:00:00Z",
        event: { type: "answer", text: "Hello.", finish: "stop" },
      },
    });
    expect(asked).toEqual([`${STREAM} after 0`]);
  });

  test("reconnects after a dropped connection from its last event, with no repeat and no gap", async () => {
    const asked: string[] = [];
    const address = await platform((request, response) => {
      const after = request.headers["last-event-id"];
      asked.push(String(after));
      streaming(response);
      if (after === "4") {
        response.write(kept(5, { type: "message", id: SESSION, text: "Hi." }));
        response.write(piece("t1/a1/1", "Hel"));
        // The connection drops mid-answer, without the stream's end.
        response.write(kept(6, { type: "attempt_dropped", session_step: "t0" }), () =>
          response.socket?.destroy(),
        );
      } else if (after === "6") {
        // A platform that sends an event the client already has again: the client gives it once.
        response.write(kept(6, { type: "attempt_dropped", session_step: "t0" }));
        response.write(piece("t1/a1/1", "lo."));
        response.write(kept(7, { type: "answer", text: "Hello.", finish: "stop" }));
      } else {
        response.end();
      }
    });
    const read = await first(connect(address).stream(SESSION, 4), 5);
    expect(shown(read)).toEqual([
      "5 message",
      "text t1/a1/1 Hel",
      "6 attempt_dropped",
      "text t1/a1/1 lo.",
      "7 answer",
    ]);
    expect(asked).toEqual(["4", "6"]);
  });

  test("gives attempt_dropped with its session step, so the app drops that attempt's pieces", async () => {
    const address = await platform((_, response) => {
      streaming(response);
      response.write(piece("t1/a1/1", "I add"));
      response.write(kept(2, { type: "attempt_dropped", session_step: "t1/a1/1" }));
      response.write(piece("t1/a1/2", "I added it."));
      response.write(kept(3, { type: "answer", text: "I added it.", finish: "stop" }));
    });
    const read = await first(connect(address).stream(SESSION, 1), 4);
    expect(shown(read)).toEqual([
      "text t1/a1/1 I add",
      "2 attempt_dropped",
      "text t1/a1/2 I added it.",
      "3 answer",
    ]);
    const dropped = read[1];
    expect(dropped?.type === "event" && dropped.event.event).toEqual({
      type: "attempt_dropped",
      session_step: "t1/a1/1",
    });
  });

  test("a refused stream is the platform's refusal, and aborting ends the stream", async () => {
    const refusing = await platform((_, response) =>
      json(response, 429, { error: "too many streams of this session" }),
    );
    const refused = first(connect(refusing).stream(SESSION), 1);
    await expect(refused).rejects.toMatchObject({ status: 429 });
    const stop = new AbortController();
    const quiet = await platform((_, response) => {
      streaming(response);
      response.write(piece("t1/a1/1", "Hel"));
    });
    const stream = connect(quiet).stream(SESSION, 0, { signal: stop.signal });
    const reading = stream[Symbol.asyncIterator]();
    expect((await reading.next()).value).toEqual({
      type: "text",
      piece: { session_step: "t1/a1/1", text: "Hel" },
    });
    stop.abort();
    expect(await reading.next()).toEqual({ done: true, value: undefined });
  });

  test("refuses a start that is not a sequence before anything is sent", async () => {
    const session = connect("http://127.0.0.1:1");
    await expect(first(session.stream(SESSION, -1), 1)).rejects.toBeInstanceOf(TypeError);
    await expect(first(session.stream("../x"), 1)).rejects.toBeInstanceOf(TypeError);
  });
});

test("the client uses no Node-only API, so it runs wherever fetch runs", () => {
  const folder = fileURLToPath(new URL("../src/client/", import.meta.url));
  for (const file of readdirSync(folder)) {
    const code = readFileSync(`${folder}${file}`, "utf8");
    expect(code, file).not.toMatch(/from "node:|\bprocess\.|\bBuffer\b|\brequire\(/);
  }
});
