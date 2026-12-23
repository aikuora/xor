// The platform API's client, generated when console is built or tested from the frozen copy of the
// contract console was written for, never changed (README, "How it works"); it is never committed.
import { defineConfig } from "orval";

export default defineConfig({
  platform: {
    input: {
      target: "contract/platform.openapi.json",
      // The sealed credential's format, published beside the platform API, which the copy refers to.
      parserOptions: {
        externalRefs: { allow: ["../../../contracts/external/sealed.schema.json"] },
      },
    },
    output: {
      target: "src/api/generated/platform.ts",
      client: "fetch",
      mode: "single",
      clean: true,
    },
  },
});
