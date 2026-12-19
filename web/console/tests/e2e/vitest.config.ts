// console's end-to-end test drives Chromium over the local stack from Node, apart from console's
// unit tests: starting the stack, deploying and the session's expiry take minutes.
export default {
  test: {
    include: ["tests/e2e/**/*.test.ts"],
    testTimeout: 10 * 60_000,
    hookTimeout: 20 * 60_000,
  },
};
