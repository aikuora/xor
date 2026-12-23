// The clients of the platform, governance, operation, deploy and events APIs, generated when the
// test is checked or run from the contracts conductor writes from its own code, so the two cannot
// differ; they are never committed. All write into one folder, so none empties it first. A stream
// takes the raw answer, which the generated reader reads as it arrives and connects again after
// its `Last-Event-ID`.
import { defineConfig } from "orval";

const SEND = { path: "send.ts", name: "send", extension: ".ts" };
const STREAM = { path: "send.ts", name: "stream", extension: ".ts" };
const CONTRACTS = "../../../../contracts/external";
/** The sealed credential's format, published beside the APIs that refer to it. */
const SEALED = { externalRefs: { allow: ["../external/sealed.schema.json"] } };

/** The client of the contract `name`, its streams by `streams`' operation ids. */
function client(name: string, streams: string[] = []) {
  return {
    input: { target: `${CONTRACTS}/${name}.openapi.json`, parserOptions: SEALED },
    output: {
      target: `generated/${name}.ts`,
      client: "fetch" as const,
      mode: "single" as const,
      override: {
        mutator: SEND,
        operations: Object.fromEntries(streams.map((id) => [id, { mutator: STREAM }])),
      },
    },
  };
}

export default defineConfig({
  platform: client("platform", ["streamSession"]),
  governance: client("governance"),
  operation: client("operation"),
  deploy: client("deploy"),
  events: client("events", ["streamEvents", "streamProjectEvents"]),
});
