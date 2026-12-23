// The session client against a stand-in platform that answers as the platform API's session routes
// do: opening, sending by id, the stream's pieces and durable events, and its reconnection.

import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { afterEach, describe, expect, test } from "vite-plus/test";

import { PlatformError, TurnUnderWay, UnexpectedAnswer, client } from "../src/client/index.ts";
import {
  SESSION,
  SESSIONS,
  STREAM,
  TOKEN,
  closePlatforms,
  connect,
  first,
  json,
  kept,
  piece,
  platform,
  shown,
  streaming,
} from "./platform.ts";

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

afterEach(closePlatforms);

describe("sessions.open", () => {
  test("opens a session with an agent and answers its id", async () => {
    const asked: string[] = [];
    const address = await platform((request, response, body) => {
      asked.push(`${request.method} ${request.url} ${body} ${request.headers.authorization}`);
      json(response, 201, { id: SESSION });
    });
    expect(await connect(address).sessions.open("assistant")).toBe(SESSION);
    expect(asked).toEqual([`POST ${SESSIONS} {"agent":"assistant"} Bearer ${TOKEN}`]);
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
    const token = () => TOKEN;
    expect(() => client({ platform: "http://127.0.0.1:1", project: "../x", token })).toThrow(
      TypeError,
    );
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

describe("sessions.open and send", () => {
  test("an answer without the id or sequence the contract names is an UnexpectedAnswer", async () => {
    const address = await platform((request, response) =>
      json(
        response,
        request.url === SESSIONS ? 201 : 202,
        request.url === SESSIONS ? null : { seq: 0 },
      ),
    );
    const session = connect(address);
    await expect(session.sessions.open("assistant")).rejects.toBeInstanceOf(UnexpectedAnswer);
    await expect(session.send(SESSION, "hi")).rejects.toBeInstanceOf(UnexpectedAnswer);
  });
});

test("the client uses no Node-only API, so it runs wherever fetch runs", () => {
  const folder = fileURLToPath(new URL("../src/client/", import.meta.url));
  for (const file of readdirSync(folder)) {
    const code = readFileSync(`${folder}${file}`, "utf8");
    expect(code, file).not.toMatch(/from "node:|\bprocess\.|\bBuffer\b|\brequire\(/);
  }
});
