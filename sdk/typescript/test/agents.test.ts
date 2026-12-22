// Agents in the manifest: each found once by object, with the models and providers it runs on,
// and two declarations with one name refused; a reference to anything undeclared does not
// type-check.

import { describe, expect, test } from "vite-plus/test";
import { z } from "zod/mini";

import { agent } from "../src/agent.ts";
import { model } from "../src/model.ts";
import { manifestOf, project } from "../src/project.ts";
import { provider } from "../src/provider.ts";
import { tool } from "../src/tool.ts";
import { addNote, anthropic, assistant, notes, standard } from "./notes.ts";

const listNotes = tool({
  name: "list_notes",
  description: "Lists the notes.",
  input: z.object({ folder: z.optional(z.string()), limit: z._default(z.number(), 10) }),
  uses: [notes.create],
  run: () => [],
});

function agentOn(name: string, on: ReturnType<typeof model>) {
  return agent({ ...assistantFields(name), model: on, tools: [addNote] });
}

function assistantFields(name: string) {
  return { name, description: `The ${name} agent`, instructions: "Help." };
}

describe("manifestOf with agents", () => {
  test("finds each model through its agents and each provider through its models, once", () => {
    const billing = provider({ name: "billing", kind: "anthropic" });
    const deep = model({
      name: "deep",
      provider: billing,
      id: "claude-sonnet-4-5",
      reasoning: "high",
      output: 32000,
    });
    const second = agentOn("second", standard);
    const third = agentOn("third", deep);
    const manifest = manifestOf(
      project({ tools: [addNote, listNotes], agents: [assistant, second, third] }),
    );
    expect(manifest.providers).toEqual([
      { name: "anthropic", kind: "anthropic" },
      { name: "billing", kind: "anthropic" },
    ]);
    expect(manifest.models).toEqual([
      { name: "standard", provider: "anthropic", id: "claude-sonnet-4-5" },
      {
        name: "deep",
        provider: "billing",
        id: "claude-sonnet-4-5",
        reasoning: "high",
        output: 32000,
      },
    ]);
    expect(manifest.agents?.map((each) => [each.name, each.model])).toEqual([
      ["assistant", "standard"],
      ["second", "standard"],
      ["third", "deep"],
    ]);
  });

  test("writes each tool's input as the JSON Schema a model writes it by", () => {
    const manifest = manifestOf(project({ tools: [listNotes] }));
    // The input as the model writes it: a field with a default may be left out.
    expect(manifest.tools[0]?.input).toEqual({
      $schema: "https://json-schema.org/draft/2020-12/schema",
      type: "object",
      properties: { folder: { type: "string" }, limit: { type: "number", default: 10 } },
    });
    expect(manifest).toMatchObject({ providers: [], models: [], agents: [] });
  });

  test("writes two providers, models or agents with one name, for the platform to refuse", () => {
    const names = (agents: Parameters<typeof project>[0]["agents"]) => {
      const written = manifestOf(project({ tools: [addNote], agents }));
      const named = (list: readonly { name: string }[] = []) => list.map((each) => each.name);
      return [named(written.providers), named(written.models), named(written.agents)];
    };
    const impostor = provider({ name: "anthropic", kind: "openai" });
    const elsewhere = model({ name: "elsewhere", provider: impostor, id: "gpt-5" });
    expect(names([assistant, agentOn("second", elsewhere)])[0]).toEqual(["anthropic", "anthropic"]);
    const again = model({ name: "standard", provider: anthropic, id: "claude-opus-4-1" });
    expect(names([assistant, agentOn("second", again)])[1]).toEqual(["standard", "standard"]);
    expect(names([assistant, assistant])[2]).toEqual(["assistant", "assistant"]);
  });

  test("writes a tool the project does not list, and refuses another of a listed one's name", () => {
    const offering = agent({ ...assistantFields("lister"), model: standard, tools: [listNotes] });
    const written = manifestOf(project({ tools: [addNote], agents: [offering] }));
    expect(written.agents?.[0]?.tools).toEqual(["list_notes"]);
    expect(written.tools.map((each) => each.name)).toEqual(["add_note"]);
    const impostor = tool({ ...listNotes, name: "add_note", run: () => null });
    const fooled = agent({ ...assistantFields("fooled"), model: standard, tools: [impostor] });
    expect(() => manifestOf(project({ tools: [addNote], agents: [fooled] }))).toThrow(
      "two tools are named add_note",
    );
  });

  test("reads an agent's fields only when the manifest is asked for", () => {
    let reads = 0;
    const counted = agent({
      ...assistantFields("counted"),
      get instructions() {
        reads += 1;
        return "Count.";
      },
      model: standard,
      tools: [addNote],
    });
    const declared = project({ tools: [addNote], agents: [counted] });
    expect(reads).toBe(0);
    manifestOf(declared);
    expect(reads).toBe(1);
  });

  test("a reference to anything undeclared does not type-check", () => {
    // @ts-expect-error: a provider is referred to by its declared object, never by its name.
    model({ name: "named", provider: "anthropic", id: "claude-sonnet-4-5" });
    // @ts-expect-error: a model is no provider.
    model({ name: "nested", provider: standard, id: "claude-sonnet-4-5" });
    // @ts-expect-error: only the kinds anthropic and openai are declared.
    provider({ name: "gemini", kind: "gemini" });
    // @ts-expect-error: a model is referred to by its declared object, never by its name.
    agent({ ...assistantFields("named"), model: "standard", tools: [addNote] });
    // @ts-expect-error: a provider is no model.
    agent({ ...assistantFields("direct"), model: anthropic, tools: [addNote] });
    // @ts-expect-error: a tool is referred to by its declared object, never by its name.
    agent({ ...assistantFields("named"), model: standard, tools: ["add_note"] });
    // @ts-expect-error: a reasoning other than low, medium or high.
    model({ name: "extreme", provider: anthropic, id: "x", reasoning: "extreme" });
    expect(true).toBe(true);
  });
});
