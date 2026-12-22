// Each model provider the newest version declares shows beside the systems by its name, with its
// kind and its own key: two providers of one kind hold two keys, a provider named like a connector
// keeps a page of its own, and each key says where it stands, needed, entered, revoked or being
// revoked until its revocation is confirmed.
import {
  RouterProvider,
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
} from "@tanstack/react-router";
import { renderToString } from "react-dom/server";
import { describe, expect, it } from "vite-plus/test";

import { cardStateOf } from "../credentials/key-card.tsx";
import { ProjectContext } from "../project/context.ts";
import { modelKeysOf, systemsOf } from "../project/model.ts";
import { PROJECT, approved, modelProvider } from "../project/testing.ts";
import type { ModelProviderKey } from "../api/generated/platform.ts";
import { providerWords } from "../versions/versions-page.tsx";
import { ModelProviders } from "./model-providers.tsx";
import { providerStateOf } from "./states.ts";

const PROVIDERS = [
  modelProvider("anthropic", "anthropic", "entered"),
  modelProvider("research", "anthropic", "needed"),
  modelProvider("notes", "openai", "revoked"),
];

function governed(models: ModelProviderKey[]) {
  const project = { ...approved(true), models };
  return {
    project,
    systems: systemsOf(project),
    models: modelKeysOf(project),
    needs: [],
    moment: "normal" as const,
    reload: async () => undefined,
  };
}

async function drawn(models: ModelProviderKey[]): Promise<string> {
  const root = createRootRoute();
  const page = createRoute({
    getParentRoute: () => root,
    path: "/$project/systems",
    component: () => (
      <ProjectContext value={governed(models)}>
        <ModelProviders />
      </ProjectContext>
    ),
  });
  const provider = createRoute({ getParentRoute: () => root, path: "/$project/models/$provider" });
  const router = createRouter({
    routeTree: root.addChildren([page, provider]),
    basepath: "/console",
    history: createMemoryHistory({ initialEntries: [`/console/${PROJECT}/systems`] }),
  });
  await router.load();
  return renderToString(<RouterProvider router={router} />);
}

describe("the model providers beside the systems", () => {
  it("show one key for each declared provider, two of one kind included", async () => {
    const keys = modelKeysOf({ ...approved(true), models: PROVIDERS });
    expect(keys.map((keyed) => keyed.target)).toEqual([
      { purpose: "model", name: "anthropic", kind: "anthropic" },
      { purpose: "model", name: "research", kind: "anthropic" },
      { purpose: "model", name: "notes", kind: "openai" },
    ]);
    expect(keys.map((keyed) => keyed.state)).toEqual(["live", "none", "revoked"]);
    const html = await drawn(PROVIDERS);
    expect(html).toContain("3 keys");
    expect(html.match(/Anthropic · Messages API/g)).toHaveLength(2);
    expect(html.match(/OpenAI · Responses API/g)).toHaveLength(1);
  });

  it("give a provider named like a connector its own page, never the connector's", async () => {
    const project = { ...approved(true), models: PROVIDERS };
    expect(systemsOf(project).map((system) => system.name)).toEqual(["notes"]);
    const html = await drawn(PROVIDERS);
    for (const name of ["anthropic", "research", "notes"]) {
      expect(html).toContain(`href="/console/${PROJECT}/models/${name}"`);
    }
    expect(html).not.toContain(`href="/console/${PROJECT}/systems/notes"`);
  });

  it("say where each key stands as it is first drawn", async () => {
    const html = await drawn(PROVIDERS);
    expect(html).toContain("Entered by you, today at");
    expect(html).toContain("Nothing leaves for research until a project admin enters its key.");
    expect(html).toContain("Being revoked. Xor no longer sends anything with it.");
  });

  it("show nothing while the version declares no provider", async () => {
    expect(await drawn([])).not.toContain("Model providers");
  });
});

describe("a model provider's key", () => {
  const [entered, needed, revoked] = modelKeysOf({ ...approved(true), models: PROVIDERS });

  it("is live once entered, and needs a key while none was entered for its name and kind", () => {
    if (entered === undefined || needed === undefined) throw new Error("the sample has both");
    expect(providerStateOf(entered, null)).toEqual({ status: "success", label: "Live" });
    expect(cardStateOf(entered, null)).toBe("sealed");
    expect(providerStateOf(needed, null)).toEqual({ status: "failure", label: "No key" });
    expect(cardStateOf(needed, null)).toBe("missing");
    expect(providerWords(entered)).toBe("anthropic (Anthropic): key entered");
    expect(providerWords(needed)).toBe("research (Anthropic): needs a key");
  });

  it("is being revoked until its revocation is read as confirmed, then revoked", () => {
    if (revoked === undefined) throw new Error("the sample has a revoked key");
    for (const read of [null, "pending"] as const) {
      expect(providerStateOf(revoked, read)).toEqual({ status: "waiting", label: "Revoking" });
      expect(cardStateOf(revoked, read)).toBe("revoking");
    }
    expect(providerStateOf(revoked, "confirmed")).toEqual({ status: "failure", label: "Revoked" });
    expect(cardStateOf(revoked, "confirmed")).toBe("revoked");
    expect(revoked.id).toBe("7d4a0f3e-8c5b-4a1d-9e0f-4b3c2d1e0f9a");
    expect(providerWords(revoked)).toBe("notes (OpenAI): key revoked");
  });
});
