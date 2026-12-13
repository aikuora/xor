// The manifest a project yields: the project format's own example, read only when asked for.

import { readFileSync } from "node:fs";

import { describe, expect, test } from "vite-plus/test";
import { z } from "zod/mini";

import { connector } from "../src/connector.ts";
import { FORMAT, manifestOf, project } from "../src/project.ts";
import { tool } from "../src/tool.ts";
import { addNote, example, notes } from "./notes.ts";

const SCHEMA = new URL("../../../contracts/external/project.schema.json", import.meta.url);

function schema(): { examples: unknown[]; "x-version": string } {
  return JSON.parse(readFileSync(SCHEMA, "utf8"));
}

describe("manifestOf", () => {
  test("writes the project format's example from the code that declares it", () => {
    expect(manifestOf(example)).toEqual(schema().examples[0]);
  });

  test("writes the format whose major the schema's version names", () => {
    expect(String(FORMAT)).toBe(schema()["x-version"].split(".")[0]);
  });

  test("reads a tool's fields only when the manifest is asked for", () => {
    let reads = 0;
    const counted = tool({
      name: "counted",
      get description() {
        reads += 1;
        return "Counts its reads";
      },
      input: z.object({}),
      uses: [notes.create],
      run: () => null,
    });
    const declared = project({ tools: [counted] });
    expect(reads).toBe(0);
    manifestOf(declared);
    expect(reads).toBe(1);
  });

  test("lists a connector no listed tool uses nowhere, and one used twice once", () => {
    const unused = connector({
      name: "unused",
      host: "api.unused.example",
      credential: { kind: "bearer" },
      endpoints: { list: { method: "GET", path: "/items", effect: "read" } },
    });
    const twice = tool({ ...toolFields("twice"), uses: [notes.create] });
    const manifest = manifestOf(project({ tools: [addNote, twice] }));
    expect(manifest.connectors.map((each) => each.name)).toEqual(["notes"]);
    expect(JSON.stringify(manifest)).not.toContain(unused.list.id);
  });

  test("refuses two tools with one name and two connectors with one name", () => {
    expect(() => manifestOf(project({ tools: [addNote, addNote] }))).toThrow(
      "two tools are named add_note",
    );
    const impostor = connector({
      name: "notes",
      host: "api.elsewhere.example",
      credential: { kind: "bearer" },
      endpoints: { create: { method: "POST", path: "/notes", effect: "write" } },
    });
    const other = tool({ ...toolFields("other"), uses: [impostor.create] });
    expect(() => manifestOf(project({ tools: [addNote, other] }))).toThrow(
      "two connectors are named notes",
    );
  });
});

function toolFields(name: string) {
  return { name, description: `The ${name} tool`, input: z.object({}), run: () => null };
}
