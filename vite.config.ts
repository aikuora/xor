// Vite+ runs Oxfmt and Oxlint on the repository's TypeScript with the limits of the system's
// TypeScript standards; warnings fail the lint task. console draws text a builder wrote, so no
// component may set markup from a string.
import { defineConfig } from "vite-plus";

export default defineConfig({
  fmt: {
    printWidth: 100,
  },
  lint: {
    plugins: ["eslint", "typescript", "unicorn", "oxc", "react"],
    rules: {
      "max-lines": ["error", { max: 400 }],
      "max-lines-per-function": ["error", { max: 60 }],
      "max-depth": ["error", { max: 4 }],
      "max-params": ["error", { max: 5 }],
      complexity: ["error", { max: 10 }],
      "typescript/no-explicit-any": "error",
      "react/no-danger": "error",
    },
    overrides: [
      {
        files: ["**/*.test.ts", "**/*.test.tsx", "**/tests/**/*.test.ts"],
        rules: { "max-lines": "off", "max-lines-per-function": "off" },
      },
    ],
  },
});
