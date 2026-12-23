// The browser's frames of the session's stream: a durable event with its sequence as the frame's
// id, so the browser connects again after it; a live piece without one; and where a stream starts.
import { describe, expect, it } from "vite-plus/test";

import { afterOf, frameOf } from "./relay.ts";

describe("a frame of the browser's stream", () => {
  it("carries a durable event on one line, with its sequence as the frame's id", () => {
    const event = {
      seq: 7,
      turn: 2,
      at: "2026-12-22T10:00:00Z",
      event: { type: "answer" as const, text: "one\ntwo", finish: "stop" },
    };
    expect(frameOf({ type: "event", event })).toBe(
      `id: 7\ndata: ${JSON.stringify({ type: "event", event })}\n\n`,
    );
  });

  it("carries a live piece without an id, since pieces are not kept", () => {
    const piece = { session_step: "4f1c", text: "Do" };
    expect(frameOf({ type: "text", piece })).toBe(
      `data: ${JSON.stringify({ type: "text", piece })}\n\n`,
    );
  });
});

describe("where the browser's stream starts", () => {
  it("is after the event its Last-Event-ID names, or from the start", () => {
    expect(afterOf("12")).toBe(12);
    expect(afterOf(undefined)).toBe(0);
    for (const header of ["", "-1", "1.5", "x", "9007199254740993"])
      expect(afterOf(header)).toBe(0);
  });
});
