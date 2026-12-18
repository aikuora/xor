// GitHub's API. The project admin enters the bearer credential in the console; no tool ever sees it.
import { connector } from "@aikuora/xor";

export const github = connector({
  name: "github",
  host: "api.github.com",
  credential: { kind: "bearer" },
  endpoints: {
    user: { method: "GET", path: "/user", effect: "read" },
  },
});
