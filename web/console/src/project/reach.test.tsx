// The map links each system to its own page through the router, under console's address, with the
// system's name kept whole in the address.
import {
  RouterProvider,
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
} from "@tanstack/react-router";
import { renderToString } from "react-dom/server";
import { describe, expect, it } from "vite-plus/test";

import type { System } from "./model.ts";
import { ReachMap } from "./reach.tsx";

const system = (name: string): System => ({
  name,
  host: "notes.example.com",
  credential: null,
  key: null,
  keyState: "none",
  actions: [],
  waiting: [],
  reach: "live",
});

async function drawn(systems: System[]): Promise<string> {
  const root = createRootRoute();
  const map = createRoute({
    getParentRoute: () => root,
    path: "/$project",
    component: () => <ReachMap name="Notes" systems={systems} project="acme" />,
  });
  const page = createRoute({
    getParentRoute: () => root,
    path: "/$project/systems/$connector",
  });
  const router = createRouter({
    routeTree: root.addChildren([map, page]),
    basepath: "/console",
    history: createMemoryHistory({ initialEntries: ["/console/acme"] }),
  });
  await router.load();
  return renderToString(<RouterProvider router={router} />);
}

describe("the map of where the AI reaches", () => {
  it("links each system to its page under console", async () => {
    const html = await drawn([system("notes"), system("crm hub")]);
    expect(html).toContain('href="/console/acme/systems/notes"');
    expect(html).toContain('href="/console/acme/systems/crm%20hub"');
  });
});
