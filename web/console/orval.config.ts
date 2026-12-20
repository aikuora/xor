// The platform API's client, generated when console is built or tested from the contract conductor
// writes from its own code, so the two cannot differ; it is never committed.
import { defineConfig } from "orval";

export default defineConfig({
  platform: {
    input: {
      target: "../../contracts/external/platform.openapi.json",
      // The sealed credential's format, published beside the platform API, which refers to it.
      parserOptions: { externalRefs: { allow: ["../external/sealed.schema.json"] } },
    },
    output: {
      target: "src/api/generated/platform.ts",
      client: "fetch",
      mode: "single",
      clean: true,
    },
  },
});
