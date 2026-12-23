// console's pages, under `/console/<project>/`: the invitation, which needs no session; then every
// page of a project admin, read once by the project's route for the pages under it.
import {
  Outlet,
  createRootRoute,
  createRoute,
  createRouter,
  useRouter,
} from "@tanstack/react-router";
import { useMemo } from "react";
import type { ReactElement } from "react";

import { ActLanding } from "./acts/landing.tsx";
import { ApprovedPage } from "./approval/approved.tsx";
import { addSearchOf, doneSearchOf } from "./apps/apps.ts";
import { loadApps } from "./apps/data.ts";
import { AddAppSection, AppsSection } from "./apps/sections.tsx";
import { ReviewPage } from "./approval/review.tsx";
import { KeySealedPage } from "./credentials/sealed.tsx";
import { InvitationPage, RefusedPage, SignInPage } from "./invitation/screens.tsx";
import { isReason } from "./invitation/refusals.ts";
import { OverviewPage } from "./overview/overview.tsx";
import { ProjectContext } from "./project/context.ts";
import { loadProject } from "./project/data.ts";
import { modelKeysOf, momentOf, needsOf, systemsOf } from "./project/model.ts";
import { Failed } from "./project/failed.tsx";
import { ModelKeySealedPage, ModelProviderPage } from "./systems/model-page.tsx";
import { SystemPage } from "./systems/system-page.tsx";
import { SystemsPage } from "./systems/systems-page.tsx";
import { VersionsPage } from "./versions/versions-page.tsx";

/** What the browser comes back with from a sign-in: an act to perform, or why it was refused. */
export interface Landing {
  act?: string;
  refused?: string;
}

export function landingOf(search: Record<string, unknown>): Landing {
  const text = (value: unknown) =>
    typeof value === "string" && value.length > 0 ? value : undefined;
  return { act: text(search.act), refused: text(search.refused) };
}

const rootRoute = createRootRoute({ component: Outlet });

const projectRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "$project",
  component: Outlet,
});

const invitationRoute = createRoute({
  getParentRoute: () => projectRoute,
  path: "invitations/$token",
  component: function Invitation(): ReactElement {
    const { project, token } = invitationRoute.useParams();
    return <InvitationPage project={project} token={token} />;
  },
});

function Governed(): ReactElement {
  const loaded = governedRoute.useLoaderData();
  const { project } = governedRoute.useParams();
  const { refused } = governedRoute.useSearch();
  const router = useRouter();
  const governed = useMemo(() => {
    if (loaded.kind !== "ready") return null;
    const systems = systemsOf(loaded.project);
    const needs = needsOf(loaded.project, systems);
    return {
      project: loaded.project,
      systems,
      models: modelKeysOf(loaded.project),
      needs,
      moment: momentOf(loaded.project, needs),
      reload: () => router.invalidate(),
    };
  }, [loaded, router]);
  if (isReason(refused)) return <RefusedPage project={project} reason={refused} />;
  if (loaded.kind === "not-admin") return <RefusedPage project={project} reason="not-admin" />;
  if (governed === null) return <SignInPage project={project} />;
  return (
    <ProjectContext value={governed}>
      <Outlet />
    </ProjectContext>
  );
}

const governedRoute = createRoute({
  getParentRoute: () => projectRoute,
  id: "governed",
  validateSearch: landingOf,
  loader: ({ params }) => loadProject(params.project),
  component: Governed,
  errorComponent: Failed,
});

const overviewRoute = createRoute({
  getParentRoute: () => governedRoute,
  path: "/",
  component: function Overview(): ReactElement {
    const { act } = overviewRoute.useSearch();
    return act ? <ActLanding id={act} /> : <OverviewPage />;
  },
});

const systemsRoute = createRoute({
  getParentRoute: () => governedRoute,
  path: "systems",
  component: SystemsPage,
});

const systemRoute = createRoute({
  getParentRoute: () => governedRoute,
  path: "systems/$connector",
  component: function System(): ReactElement {
    return <SystemPage connector={systemRoute.useParams().connector} />;
  },
});

const sealedRoute = createRoute({
  getParentRoute: () => governedRoute,
  path: "systems/$connector/sealed",
  component: function Sealed(): ReactElement | null {
    const { connector } = sealedRoute.useParams();
    return <KeySealedPage target={{ purpose: "connector", name: connector }} />;
  },
});

// A model provider's pages sit apart from the systems', so a provider named like a connector, or
// like a system's own page, never takes its place.
const modelRoute = createRoute({
  getParentRoute: () => governedRoute,
  path: "models/$provider",
  component: function Model(): ReactElement {
    return <ModelProviderPage provider={modelRoute.useParams().provider} />;
  },
});

const modelSealedRoute = createRoute({
  getParentRoute: () => governedRoute,
  path: "models/$provider/sealed",
  component: function ModelSealed(): ReactElement | null {
    return <ModelKeySealedPage provider={modelSealedRoute.useParams().provider} />;
  },
});

const versionsRoute = createRoute({
  getParentRoute: () => governedRoute,
  path: "versions",
  component: VersionsPage,
});

const reviewRoute = createRoute({
  getParentRoute: () => governedRoute,
  path: "approve",
  component: ReviewPage,
});

const approvedRoute = createRoute({
  getParentRoute: () => governedRoute,
  path: "approved/$version",
  component: function Approved(): ReactElement {
    return <ApprovedPage number={Number(approvedRoute.useParams().version)} />;
  },
});

// The apps are read when one of their pages opens, not with the rest of the project, since no other
// page draws them.
const appsRoute = createRoute({
  getParentRoute: () => governedRoute,
  path: "apps",
  loader: ({ params }) => loadApps(params.project),
  component: Outlet,
  errorComponent: Failed,
});

const appsListRoute = createRoute({
  getParentRoute: () => appsRoute,
  path: "/",
  validateSearch: doneSearchOf,
  component: function Apps(): ReactElement {
    return <AppsSection issuers={appsRoute.useLoaderData()} search={appsListRoute.useSearch()} />;
  },
});

const addAppRoute = createRoute({
  getParentRoute: () => appsRoute,
  path: "add",
  validateSearch: addSearchOf,
  component: function AddApp(): ReactElement {
    return <AddAppSection issuers={appsRoute.useLoaderData()} search={addAppRoute.useSearch()} />;
  },
});

const routeTree = rootRoute.addChildren([
  projectRoute.addChildren([
    invitationRoute,
    governedRoute.addChildren([
      overviewRoute,
      systemsRoute,
      systemRoute,
      sealedRoute,
      modelRoute,
      modelSealedRoute,
      versionsRoute,
      reviewRoute,
      approvedRoute,
      appsRoute.addChildren([appsListRoute, addAppRoute]),
    ]),
  ]),
]);

export function makeRouter(history?: Parameters<typeof createRouter>[0]["history"]) {
  return createRouter({ routeTree, basepath: "/console", history, defaultPendingMinMs: 0 });
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof makeRouter>;
  }
}
