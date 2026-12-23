// The pages' build: one page and its assets, each a file of its own, so the app's server serves
// them under a content security policy with no inline code and no `data:` source; and the tests of
// the pages' logic and of the server.
import tailwind from "@tailwindcss/vite";

/** The one script the pages load, React, the router and the components with it, minified. */
const SCRIPT_KB = 600;

interface Warning {
  readonly code?: string;
}

/**
 * Every warning of the bundler but React's "use client", which marks server components'
 * boundaries, and these pages, bundled for the browser alone, have none.
 */
function warned(warning: Warning, warn: (warning: Warning) => void): void {
  if (warning.code !== "MODULE_LEVEL_DIRECTIVE") warn(warning);
}

// A plain object, not `defineConfig`: its types and the Tailwind plugin's come from copies of Vite
// that TypeScript 7 cannot compare.
export default {
  plugins: [tailwind()],
  build: {
    assetsInlineLimit: 0,
    chunkSizeWarningLimit: SCRIPT_KB,
    modulePreload: { polyfill: false },
    rolldownOptions: { onwarn: warned },
  },
  test: { include: ["src/**/*.test.{ts,tsx}", "server/**/*.test.ts"] },
};
