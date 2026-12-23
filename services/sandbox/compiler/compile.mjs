// Compiles a project's bundle into its WebAssembly component with ComponentizeJS, for sandbox's
// builds. sandbox runs it in an empty folder holding only `project.js`, with an environment of only
// its user's home, and kills it past the build's time limit. The bundle's top-level code runs while
// it compiles, inside ComponentizeJS's WebAssembly sandbox, which has no sockets and sees only that
// folder, and of the environment only the home's path: wizer, which runs it, passes it its own
// environment, and its Wasmtime finds the home of its cache only through `HOME`.
//
//   node compile.mjs <tool.wit> <folder>    reads <folder>/project.js, writes <folder>/project.wasm

import { writeFile } from "node:fs/promises";
import { join } from "node:path";

import { componentize } from "@bytecodealliance/componentize-js";

const [wit, folder] = process.argv.slice(2);
if (wit === undefined || folder === undefined) {
  process.stderr.write("usage: node compile.mjs <tool.wit> <folder>\n");
  process.exit(2);
}

try {
  const { component } = await componentize({
    sourcePath: join(folder, "project.js"),
    witPath: wit,
    worldName: "project",
    // The component reaches nothing but the connector: no clock, randomness, output or network.
    disableFeatures: ["stdio", "random", "clocks", "http", "fetch-event"],
    env: process.env.HOME === undefined ? {} : { HOME: process.env.HOME },
  });
  await writeFile(join(folder, "project.wasm"), component);
} catch (error) {
  process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
  process.exit(1);
}
