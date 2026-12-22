// console's end-to-end test drives Chromium over the local stack from Node, apart from console's
// unit tests: starting the stack, deploying, the session's expiry and a model call lost with egress
// take minutes.
export default {
  test: {
    include: ["tests/e2e/**/*.test.ts"],
    testTimeout: 10 * 60_000,
    hookTimeout: 20 * 60_000,
  },
};
