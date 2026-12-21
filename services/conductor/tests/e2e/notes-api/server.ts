// The notes API of the end-to-end tests: a tiny external system that keeps notes in memory and
// opens only with one of its keys. `POST /notes` answers with the Authorization header it received,
// so the tests prove `egress` strikes the key from what comes back. It has two keys: the one
// `vault` reads from its configuration for the fixture's project, and, when set, one that only a
// project admin enters in console; each note names which of the two created it, so a test sees
// which key a call carried without the API ever answering a key. It also keeps when each list of
// the notes was received, which `GET /reads` answers, so a test times when a read left `egress`.

import { createServer } from "node:http";
import type { IncomingMessage, ServerResponse } from "node:http";

/** Which key opened a request: `vault`'s configured one, or the one entered in console. */
type Key = "configured" | "entered";

interface Note {
  id: number;
  text: string;
  received_at: string;
  key: Key;
}

const BODY_LIMIT_BYTES = 64 * 1024;
/** The most receipt times of lists kept, the oldest dropped first. */
const READS_KEPT = 10_000;
const configured = process.env.NOTES_API_KEY ?? "";
const entered = process.env.NOTES_API_ENTERED_KEY ?? "";
const port = Number(process.env.NOTES_API_PORT ?? "8080");
const notes: Note[] = [];
/** When each `GET /notes` was received, in order. */
const reads: string[] = [];

if (configured.length === 0) {
  throw new Error("NOTES_API_KEY is not set");
}
if (entered === configured) {
  throw new Error("NOTES_API_ENTERED_KEY must differ from NOTES_API_KEY");
}

function answer(response: ServerResponse, status: number, body: unknown): void {
  response.writeHead(status, { "content-type": "application/json" });
  response.end(JSON.stringify(body));
}

async function read(request: IncomingMessage): Promise<string | undefined> {
  let text = "";
  for await (const chunk of request) {
    text += String(chunk);
    if (text.length > BODY_LIMIT_BYTES) {
      return undefined;
    }
  }
  return text;
}

function textOf(body: string | undefined): string | undefined {
  try {
    const parsed: unknown = JSON.parse(body ?? "");
    if (typeof parsed === "object" && parsed !== null && "text" in parsed) {
      return typeof parsed.text === "string" ? parsed.text : undefined;
    }
  } catch {
    return undefined;
  }
  return undefined;
}

/** The key the request's Authorization header carries, if it is one of the API's. */
function keyOf(request: IncomingMessage): Key | undefined {
  const authorization = request.headers.authorization;
  if (authorization === `Bearer ${configured}`) {
    return "configured";
  }
  if (entered.length > 0 && authorization === `Bearer ${entered}`) {
    return "entered";
  }
  return undefined;
}

async function create(request: IncomingMessage, response: ServerResponse, key: Key): Promise<void> {
  const text = textOf(await read(request));
  if (text === undefined) {
    answer(response, 400, { error: 'the body must be {"text": string}' });
    return;
  }
  const note = { id: notes.length + 1, text, received_at: new Date().toISOString(), key };
  notes.push(note);
  answer(response, 201, { ...note, seen_authorization: request.headers.authorization });
}

function listed(response: ServerResponse): void {
  reads.push(new Date().toISOString());
  reads.splice(0, Math.max(0, reads.length - READS_KEPT));
  answer(response, 200, notes);
}

async function route(request: IncomingMessage, response: ServerResponse): Promise<void> {
  const key = keyOf(request);
  if (request.url !== "/notes" && request.url !== "/reads") {
    answer(response, 404, { error: "not found" });
  } else if (key === undefined) {
    answer(response, 401, { error: "the key is missing or wrong" });
  } else if (request.method === "GET" && request.url === "/reads") {
    answer(response, 200, reads);
  } else if (request.method === "GET") {
    listed(response);
  } else if (request.method === "POST" && request.url === "/notes") {
    await create(request, response, key);
  } else {
    answer(response, 405, { error: "method not allowed" });
  }
}

createServer((request, response) => {
  route(request, response).catch(() => answer(response, 500, { error: "internal error" }));
}).listen(port);
