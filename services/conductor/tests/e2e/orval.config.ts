// The clients of the operation and deploy APIs, generated when the test is checked or run from the
// contracts conductor writes from its own code, so the two cannot differ; they are never
// committed. Both write into one folder, so neither empties it first.
import { defineConfig } from "orval";

const SEND = { path: "send.ts", name: "send", extension: ".ts" };

export default defineConfig({
  operation: {
    input: {
      target: "../../../../contracts/external/operation.openapi.json",
      // The sealed credential's format, published beside the operation API, which refers to it.
      parserOptions: { externalRefs: { allow: ["../external/sealed.schema.json"] } },
    },
    output: {
      target: "generated/operation.ts",
      client: "fetch",
      mode: "single",
      override: { mutator: SEND },
    },
  },
  deploy: {
    input: { target: "../../../../contracts/external/deploy.openapi.json" },
    output: {
      target: "generated/deploy.ts",
      client: "fetch",
      mode: "single",
      override: { mutator: SEND },
    },
  },
});
