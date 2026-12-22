// The notes web app's server: its configuration from the environment, its built pages, and the
// routes on `node:http`, until it is told to stop.
import { createServer } from "node:http";

import { Assets } from "./assets.ts";
import { configOf } from "./config.ts";
import type { Config } from "./config.ts";
import { logTo } from "./log.ts";
import { provider } from "./provider.ts";
import { handler } from "./routes.ts";

/** The configuration and the pages, or the reason the server cannot start, and it stops. */
function configured(): { config: Config; assets: Assets } {
  try {
    const config = configOf(process.env);
    return { config, assets: new Assets(config.assets) };
  } catch (error) {
    process.stderr.write(`${error instanceof Error ? error.message : String(error)}\n`);
    return process.exit(1);
  }
}

const log = logTo(process.stdout);
const { config, assets } = configured();
const server = createServer(handler({ config, provider: provider(config), assets, log }));
server.listen(config.port, () => log({ listening: config.port }));

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, () => {
    server.close();
    // A browser's stream of events would hold the server open; it connects again once it is back.
    server.closeAllConnections();
  });
}
