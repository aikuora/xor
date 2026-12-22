// What the chat shows of a turn: the answer's text piece by piece as the model writes it, each tool
// call with its input, the approval it waits for and its result, and why the turn ended. When an
// attempt is dropped, its pieces are erased at a terminal, or marked as dropped elsewhere, and the
// next attempt is shown afresh; a whole answer that differs from its pieces is shown again whole.
import { clearScreenDown, cursorTo, moveCursor } from "node:readline";

import type { SessionEvent, SessionEventKind, Streamed } from "@aikuora/xor/client";

const AGENT = "assistant> ";

/** The answer being written: its session step and the text shown for it since `AGENT`. */
interface Live {
  readonly step: string;
  text: string;
}

export class Screen {
  readonly #out: NodeJS.WriteStream;
  #live: Live | undefined;

  constructor(out: NodeJS.WriteStream) {
    this.#out = out;
  }

  /** Shows what `streamed` says. */
  show(streamed: Streamed): void {
    if (streamed.type === "text") {
      this.#piece(streamed.piece.session_step, streamed.piece.text);
    } else {
      this.#event(streamed.event);
    }
  }

  #piece(step: string, text: string): void {
    if (this.#live?.step !== step) {
      this.#end();
      this.#live = { step, text: "" };
      this.#out.write(AGENT);
    }
    this.#live.text += text;
    this.#out.write(text);
  }

  /** Ends the answer being written, on its own line. */
  #end(): void {
    if (this.#live !== undefined) {
      this.#out.write("\n");
      this.#live = undefined;
    }
  }

  /** Takes back the answer being written: erased at a terminal, else marked when it was `lost`. */
  #erase(lost: boolean): void {
    const live = this.#live;
    if (live === undefined) {
      return;
    }
    this.#live = undefined;
    if (!this.#out.isTTY) {
      this.#out.write(lost ? "\n(that answer was lost; it is written again)\n" : "\n");
      return;
    }
    const columns = Math.max(1, this.#out.columns);
    const rows = `${AGENT}${live.text}`
      .split("\n")
      .reduce((sum, line) => sum + Math.max(1, Math.ceil(line.length / columns)), 0);
    moveCursor(this.#out, 0, 1 - rows);
    cursorTo(this.#out, 0);
    clearScreenDown(this.#out);
  }

  #event(kept: SessionEvent): void {
    const event = kept.event;
    if (event.type === "attempt_dropped") {
      if (this.#live?.step === event.session_step) {
        this.#erase(true);
      }
    } else if (event.type === "answer") {
      this.#answer(event.text);
    } else {
      this.#end();
      this.#out.write(said(event));
    }
  }

  /** The whole answer: already shown when its pieces said it, else shown whole. */
  #answer(text: string): void {
    if (this.#live?.text === text) {
      this.#end();
      return;
    }
    this.#erase(false);
    if (text !== "") {
      this.#out.write(`${AGENT}${text}\n`);
    }
  }
}

/** The line a tool's result shows: its output, or its error's code. */
function result(event: Extract<SessionEventKind, { type: "tool_result" }>): string {
  return event.state === "succeeded"
    ? `  result: ${JSON.stringify(event.output)}\n`
    : `  failed: ${event.error?.code ?? "no code"}\n`;
}

/** The line a turn's end shows, when it ended for another reason than an answer. */
function ended(event: Extract<SessionEventKind, { type: "turn_ended" }>): string {
  if (event.reason === "answered") {
    return "";
  }
  const code = event.code ? `, ${event.code}` : "";
  return `  (the turn ended: ${event.reason}${code})\n`;
}

/** The lines a durable event other than an answer or a dropped attempt shows. */
function said(event: SessionEventKind): string {
  switch (event.type) {
    case "tool_call":
      return `  tool ${event.tool} (${event.tool_call_id}) with ${JSON.stringify(event.input)}\n`;
    case "tool_waiting":
      return `  waiting for approval ${event.approval_id}\n`;
    case "tool_result":
      return result(event);
    case "turn_ended":
      return ended(event);
    default:
      return "";
  }
}
