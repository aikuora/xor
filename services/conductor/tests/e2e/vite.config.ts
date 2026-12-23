// The engine's end-to-end tests run from Node over the local stack, which each starts and removes:
// starting it and building each version take minutes, and one test's stack at a time is what the
// machine holds, so the files run one after another.
export default {
  test: {
    include: ["**/*.test.ts"],
    exclude: ["**/node_modules/**"],
    fileParallelism: false,
    testTimeout: 5 * 60_000,
    hookTimeout: 20 * 60_000,
  },
};
