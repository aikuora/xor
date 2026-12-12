// The notes API of the end-to-end test: a tiny external system that keeps notes in memory and
// opens only with its key. `POST /notes` answers with the Authorization header it received, so the
// test proves `egress` strikes the key from what comes back.

import { createServer } from "node:http";
import type { IncomingMessage, ServerResponse } from "node:http";

interface Note {
  id: number;
  text: string;
  received_at: string;
}

const BODY_LIMIT_BYTES = 64 * 1024;
const key = process.env.NOTES_API_KEY ?? "";
const port = Number(process.env.NOTES_API_PORT ?? "8080");
const notes: Note[] = [];

if (key.length === 0) {
  throw new Error("NOTES_API_KEY is not set");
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

async function create(request: IncomingMessage, response: ServerResponse): Promise<void> {
  const text = textOf(await read(request));
  if (text === undefined) {
    answer(response, 400, { error: 'the body must be {"text": string}' });
    return;
  }
  const note = { id: notes.length + 1, text, received_at: new Date().toISOString() };
  notes.push(note);
  answer(response, 201, { ...note, seen_authorization: request.headers.authorization });
}

async function route(request: IncomingMessage, response: ServerResponse): Promise<void> {
  if (request.url !== "/notes") {
    answer(response, 404, { error: "not found" });
  } else if (request.headers.authorization !== `Bearer ${key}`) {
    answer(response, 401, { error: "the key is missing or wrong" });
  } else if (request.method === "POST") {
    await create(request, response);
  } else if (request.method === "GET") {
    answer(response, 200, notes);
  } else {
    answer(response, 405, { error: "method not allowed" });
  }
}

createServer((request, response) => {
  route(request, response).catch(() => answer(response, 500, { error: "internal error" }));
}).listen(port);
