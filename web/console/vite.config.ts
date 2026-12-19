// console's build: one page and its assets under `/console/`, as conductor serves them, with every
// asset a file of its own, so the page runs under a content security policy with no `data:` source.
import tailwind from "@tailwindcss/vite";

/** The one script console loads, React, its router and the components with it, minified. */
const SCRIPT_KB = 800;

// A plain object, not `defineConfig`: its types and the Tailwind plugin's come from copies of Vite
// that TypeScript 7 cannot compare.
export default {
  base: "/console/",
  plugins: [tailwind()],
  build: {
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
    chunkSizeWarningLimit: SCRIPT_KB,
    rolldownOptions: {
      // React's "use client" marks server components' boundaries, which a page bundled for the
      // browser alone has none of.
      onwarn(warning: { code?: string }, warn: (warning: { code?: string }) => void) {
        if (warning.code !== "MODULE_LEVEL_DIRECTIVE") warn(warning);
      },
    },
  },
  test: {
    include: ["src/**/*.test.{ts,tsx}"],
  },
};
