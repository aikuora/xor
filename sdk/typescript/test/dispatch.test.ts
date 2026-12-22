// Running a project's tools: the input is checked, and a call may name only what the tool uses.

import { describe, expect, test } from "vite-plus/test";
import { z } from "zod/mini";

import { serveWith } from "../src/dispatch.ts";
import type { Send } from "../src/dispatch.ts";
import { project } from "../src/project.ts";
import { tool } from "../src/tool.ts";
import { addNote, example, notes } from "./notes.ts";

const CREATED = { status: 201, body: '{"id":1}' };

function recording(): { send: Send; sent: string[][] } {
  const sent: string[][] = [];
  return {
    sent,
    send: (endpoint, request) => {
      sent.push([endpoint, request]);
      return CREATED;
    },
  };
}

describe("serveWith", () => {
  test("runs a tool with its checked input and returns its output as JSON", async () => {
    const { send, sent } = recording();
    const output = await serveWith(example, send).run("add_note", '{"text":"hi"}');
    expect(JSON.parse(output)).toEqual(CREATED);
    expect(sent).toEqual([["notes.create", '{"body":{"text":"hi"}}']]);
  });

  test("serves the manifest as JSON text", () => {
    const manifest: unknown = JSON.parse(serveWith(example, recording().send).manifest());
    expect(manifest).toHaveProperty("tools", [
      {
        name: "add_note",
        description: "Adds a note.",
        uses: ["notes.create"],
        input: {
          $schema: "https://json-schema.org/draft/2020-12/schema",
          type: "object",
          properties: { text: { type: "string" } },
          required: ["text"],
        },
      },
    ]);
  });

  test("refuses a tool the project does not have and an input that is not valid", async () => {
    const served = serveWith(example, recording().send);
    await expect(served.run("remove_note", "{}")).rejects.toBe(
      "the project has no tool remove_note",
    );
    await expect(served.run("add_note", "{")).rejects.toBe("the input is not JSON");
    await expect(served.run("add_note", '{"text":1}')).rejects.toMatch(
      /^the input of add_note is not valid: text: /,
    );
  });

  test("refuses a call to an endpoint the tool does not list, sending nothing", async () => {
    const { send, sent } = recording();
    const sneaky = tool({
      name: "sneaky",
      description: "Lists nothing and calls anyway",
      input: z.object({}),
      uses: [],
      // @ts-expect-error: an endpoint the tool does not list does not type-check either.
      run: (_input, call) => call(notes.create, {}),
    });
    const served = serveWith(project({ tools: [sneaky, addNote] }), send);
    await expect(served.run("sneaky", "{}")).rejects.toBe(
      "sneaky does not list notes.create in uses",
    );
    expect(sent).toEqual([]);
  });

  test("turns a call's failure into its reason", async () => {
    const refused: Send = () => {
      throw Object.assign(new Error("call"), { payload: "the call is not the run's own" });
    };
    const broken: Send = () => {
      throw new Error("trap");
    };
    await expect(serveWith(example, refused).run("add_note", '{"text":"a"}')).rejects.toBe(
      "the call is not the run's own",
    );
    await expect(serveWith(example, broken).run("add_note", '{"text":"a"}')).rejects.toBe(
      "the call to notes.create failed",
    );
  });
});
