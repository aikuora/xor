// The build `@aikuora/xor` provides: Vite bundles the project's entry, its `package.json` `main`,
// with every dependency into `.xor/build/project.js`, the one module the platform compiles into
// the project's component. Only the tool interface stays outside the bundle.

import { readFileSync } from "node:fs";
import { relative, resolve } from "node:path";

import type { Plugin, UserConfig } from "vite";

import { apply, EnvironmentError, NODE_ENV, PUBLIC_PREFIX, replacements } from "./environment.ts";

/** Where the bundle is written, under the project's folder. */
export const OUT_DIR = ".xor/build";
/** The bundle's file name. */
export const BUNDLE = "project.js";

const ENTRY = "xor:entry";
const RESOLVED_ENTRY = "\0xor:entry";
const SOURCE = /\.[cm]?[jt]sx?$/;

/** The project's entry file, from its `package.json` `main`. */
function entryOf(root: string): string {
  const manifest: unknown = JSON.parse(readFileSync(resolve(root, "package.json"), "utf8"));
  const main =
    typeof manifest === "object" && manifest !== null && "main" in manifest
      ? manifest.main
      : undefined;
  if (typeof main !== "string" || main.length === 0) {
    throw new Error("the project's package.json has no main: point it to the entry file");
  }
  return resolve(root, main);
}

/** The bundle's entry: the project's default export, served through the tool interface. */
function entry(root: string): Plugin {
  return {
    name: "xor:entry",
    resolveId: (id) => (id === ENTRY ? RESOLVED_ENTRY : null),
    load: (id) =>
      id === RESOLVED_ENTRY
        ? [
            `import declared from ${JSON.stringify(entryOf(root))};`,
            `import { serve } from "@aikuora/xor/runtime";`,
            `const served = serve(declared);`,
            `export const manifest = served.manifest;`,
            `export const run = served.run;`,
          ].join("\n")
        : null,
  };
}

/** The parser's language for a source file. */
function languageOf(id: string): "js" | "ts" | "jsx" | "tsx" {
  const typed = /\.[cm]?tsx?$/.test(id);
  if (id.endsWith("x")) {
    return typed ? "tsx" : "jsx";
  }
  return typed ? "ts" : "js";
}

/** Replaces the variables the project's own code reads, and fails on any other. */
function environment(root: string): Plugin {
  return {
    name: "xor:environment",
    enforce: "pre",
    transform(code, id) {
      if (id.includes("/node_modules/") || id.startsWith("\0") || !SOURCE.test(id)) {
        return null;
      }
      const program = this.parse(code, { lang: languageOf(id) });
      try {
        return { code: apply(code, replacements(program, relative(root, id), process.env)) };
      } catch (error) {
        if (error instanceof EnvironmentError) {
          this.error(error.message);
        }
        throw error;
      }
    },
  };
}

/** The Vite configuration of a project, rooted at the folder Vite runs in. */
export function config(root: string = process.cwd()): UserConfig {
  return {
    root,
    envDir: false,
    envPrefix: PUBLIC_PREFIX,
    define: { [`process.env.${NODE_ENV}`]: JSON.stringify(process.env[NODE_ENV] ?? "production") },
    plugins: [entry(root), environment(root)],
    build: {
      outDir: OUT_DIR,
      emptyOutDir: true,
      minify: false,
      target: "es2024",
      rolldownOptions: {
        input: ENTRY,
        preserveEntrySignatures: "strict",
        external: [/^xor:tool\//],
        output: { format: "es", entryFileNames: BUNDLE, codeSplitting: false },
      },
    },
  };
}

export default config();
