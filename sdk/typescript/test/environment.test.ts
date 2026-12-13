// The environment check, on parsed code and through a real build of a project.

import { fileURLToPath } from "node:url";

import { build, parseAst } from "vite";
import type { InlineConfig, Rolldown } from "vite";
import { afterEach, describe, expect, test } from "vite-plus/test";

import { apply, replacements } from "../src/environment.ts";
import { BUNDLE, config } from "../src/vite.ts";

const ENVIRONMENT = { NODE_ENV: "production", XOR_PUBLIC_HOST: "api.é.example", HOME: "/home/x" };

function replaced(code: string): string {
  const program = parseAst(code, { lang: "ts" });
  return apply(code, replacements(program, "index.ts", ENVIRONMENT));
}

describe("replacements", () => {
  test("replaces NODE_ENV and XOR_PUBLIC_* by name, and undefined when unset", () => {
    const code =
      '// é\nconst a = process.env.XOR_PUBLIC_HOST as string;\nprocess.env["NODE_ENV"];\n';
    expect(replaced(code)).toBe('// é\nconst a = "api.é.example" as string;\n"production";\n');
    expect(replaced("process.env.XOR_PUBLIC_UNSET;")).toBe("undefined;");
  });

  test("refuses any other variable, naming it and the file", () => {
    expect(() => replaced("const home = process.env.HOME;")).toThrow(
      "index.ts reads process.env.HOME: a project may read only NODE_ENV and variables named XOR_PUBLIC_*",
    );
    expect(() => replaced('const t = process["env"].SECRET_TOKEN;')).toThrow(
      "reads process.env.SECRET_TOKEN",
    );
  });

  test("refuses process.env as a whole and by a computed name", () => {
    expect(() => replaced("const { HOME } = process.env;")).toThrow("reads process.env as a whole");
    expect(() => replaced("const name = 'HOME'; process.env[name];")).toThrow(
      "reads process.env by a computed name",
    );
  });
});

const FIXTURES = fileURLToPath(new URL("./fixtures/", import.meta.url));
const SDK = fileURLToPath(new URL("../src/", import.meta.url));

/** The build of a fixture project, in memory, with `@aikuora/xor` read from its sources. */
async function bundle(name: string): Promise<string> {
  const base = config(`${FIXTURES}${name}`);
  const inline: InlineConfig = {
    ...base,
    configFile: false,
    logLevel: "silent",
    resolve: {
      alias: [
        { find: /^@aikuora\/xor\/runtime$/, replacement: `${SDK}runtime.ts` },
        { find: /^@aikuora\/xor$/, replacement: `${SDK}index.ts` },
      ],
    },
    build: { ...base.build, write: false },
  };
  const outputs = [await build(inline)].flat() as Rolldown.RolldownOutput[];
  const chunk = outputs.flatMap((output) => output.output).find((each) => each.fileName === BUNDLE);
  return chunk?.type === "chunk" ? chunk.code : "";
}

describe("the build", () => {
  afterEach(() => {
    delete process.env["XOR_PUBLIC_NOTES_HOST"];
  });

  test("bundles the project into one module that exports the tool interface", async () => {
    process.env["XOR_PUBLIC_NOTES_HOST"] = "env.notes.example";
    const code = await bundle("notes");
    expect(code).toContain('import { call } from "xor:tool/connector@0.2.0"');
    expect(code).toContain("export { manifest, run }");
    expect(code).toContain('host: "env.notes.example"');
    expect(code).toContain(`Adds a note (${String(process.env["NODE_ENV"])})`);
    expect(code).not.toContain("process.env");
  });

  test("fails on a project that reads another variable, naming it and the file", async () => {
    await expect(bundle("secret")).rejects.toThrow("index.ts reads process.env.SECRET_TOKEN");
  });
});
