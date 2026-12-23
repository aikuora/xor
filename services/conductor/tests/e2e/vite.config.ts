// The engine's end-to-end test runs from Node over the local stack, which it starts and removes:
// starting it and building each version take minutes.
export default {
  test: {
    include: ["**/*.test.ts"],
    exclude: ["**/node_modules/**"],
    testTimeout: 5 * 60_000,
    hookTimeout: 20 * 60_000,
  },
};
