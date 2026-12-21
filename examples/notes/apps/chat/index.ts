// A terminal chat with the notes project's assistant: it opens a session and its stream, then reads
// a line, sends it, and shows the turn as it happens, until standard input ends.
import { createInterface } from "node:readline";
import { setTimeout as pause } from "node:timers/promises";

import { PlatformError, client } from "@aikuora/xor/client";
import type { Client, Sent, Streamed } from "@aikuora/xor/client";

import { USAGE, configuration } from "./config.ts";
import { Screen } from "./screen.ts";

/** How many times a message is sent when the platform could not be reached. */
const SEND_ATTEMPTS = 3;
/** How long the chat waits before it sends a message again. */
const SEND_PAUSE_MS = 1000;

/**
 * Sends `text`, again with the same id when the platform could not be reached, so a message that
 * did arrive starts its turn once.
 */
async function send(xor: Client, session: string, text: string): Promise<Sent> {
  const id = crypto.randomUUID();
  for (let attempt = 1; ; attempt += 1) {
    try {
      return await xor.send(session, text, id);
    } catch (error) {
      if (error instanceof PlatformError || attempt === SEND_ATTEMPTS) {
        throw error;
      }
      await pause(SEND_PAUSE_MS);
    }
  }
}

/** The session's stream, shown as it arrives, and where its turns have got to. */
class Turns {
  #ended = 0;
  #open = true;
  #wake: (() => void) | undefined;

  /** Shows `stream` until it ends, open before the first message so no piece is missed. */
  async follow(stream: AsyncIterable<Streamed>, screen: Screen): Promise<void> {
    try {
      for await (const streamed of stream) {
        screen.show(streamed);
        if (streamed.type === "event" && streamed.event.event.type === "turn_ended") {
          this.#ended = streamed.event.seq;
          this.#wake?.();
        }
      }
    } catch (error) {
      process.stdout.write(
        `  the stream ended: ${error instanceof Error ? error.message : String(error)}\n`,
      );
    } finally {
      this.#open = false;
      this.#wake?.();
    }
  }

  /** Waits until the turn of the message kept as `after` ended, or the stream did. */
  async ended(after: number): Promise<void> {
    while (this.#open && this.#ended <= after) {
      await new Promise<void>((wake) => (this.#wake = wake));
    }
  }
}

async function chat(): Promise<void> {
  const config = configuration(process.argv.slice(2), process.env);
  if (typeof config === "string") {
    process.stderr.write(`${config}\n${USAGE}\n`);
    process.exitCode = 2;
    return;
  }
  const xor = client({ platform: config.platform, project: config.project });
  const session = await xor.sessions.open(config.agent);
  const stop = new AbortController();
  const turns = new Turns();
  const following = turns.follow(
    xor.stream(session, 0, { signal: stop.signal }),
    new Screen(process.stdout),
  );
  const lines = createInterface({ input: process.stdin, output: process.stdout, prompt: "you> " });
  let reading = true;
  lines.on("close", () => (reading = false));
  process.stdout.write(`Session ${session} with ${config.agent}. End with Ctrl-D.\n`);
  lines.prompt();
  for await (const line of lines) {
    const text = line.trim();
    if (text !== "") {
      try {
        await turns.ended((await send(xor, session, text)).seq);
      } catch (error) {
        process.stdout.write(`  ${error instanceof Error ? error.message : String(error)}\n`);
      }
    }
    if (reading) {
      lines.prompt();
    }
  }
  stop.abort();
  await following;
}

try {
  await chat();
} catch (error) {
  process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
  process.exitCode = 1;
}
