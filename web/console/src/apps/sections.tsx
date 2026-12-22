// The apps' pages as their routes draw them, from the apps the platform answered: the list, where
// removing an app asks for the act and leaves to sign in again; and the page that adds one, which
// asks for its act once the client id is one the page cannot refuse itself.
import { Navigate } from "@tanstack/react-router";
import { useState } from "react";
import type { ReactElement } from "react";

import { appActRequest } from "../acts/ask.ts";
import { useAsking } from "../acts/asking.ts";
import { ConfirmItsYou } from "../acts/confirm.tsx";
import type { Asking } from "../acts/confirm.tsx";
import { useProject } from "../project/context.ts";
import { AddAppPage } from "./add-page.tsx";
import { AppsPage } from "./apps-page.tsx";
import { shownDone } from "./apps.ts";
import type { AddSearch, AppAt, DoneSearch, TrustedIssuer } from "./apps.ts";
import { RemoveAppDialog } from "./remove-dialog.tsx";

export function AppsSection({
  issuers,
  search,
}: {
  issuers: TrustedIssuer[];
  search: DoneSearch;
}): ReactElement {
  const [removing, setRemoving] = useState<AppAt | null>(null);
  const asking = useAsking();
  const close = () => {
    asking.reset();
    setRemoving(null);
  };
  return (
    <>
      <AppsPage issuers={issuers} done={shownDone(search, issuers)} onRemove={setRemoving} />
      <RemoveAppDialog
        app={removing}
        busy={asking.busy}
        failed={asking.failed}
        onClose={close}
        onRemove={(app) => asking.ask(appActRequest("remove_app", app))}
      />
    </>
  );
}

export function AddAppSection({
  issuers,
  search,
}: {
  issuers: TrustedIssuer[];
  search: AddSearch;
}): ReactElement {
  const { project } = useProject();
  const [asking, setAsking] = useState<Asking | null>(null);
  const apps = { to: "/$project/apps", params: { project: project.id } };
  const trusted = issuers.find((each) => each.issuer === search.issuer);
  if (trusted === undefined) return <Navigate {...apps} replace />;
  const clientId = search.client ?? "";
  // What the project lists now is said first, even of a client id the platform refused.
  const listed = trusted.apps.some((app) => app.clientId === clientId);
  const add = (typed: string) =>
    setAsking({
      purpose: `To add ${typed}`,
      request: appActRequest("add_app", { issuer: trusted.issuer, clientId: typed }),
    });
  return (
    <>
      <AddAppPage
        trusted={trusted}
        clientId={clientId}
        refusal={listed ? "listed" : (search.refusal ?? null)}
        back={{ label: "Cancel", ...apps }}
        onContinue={add}
      />
      <ConfirmItsYou asking={asking} onClose={() => setAsking(null)} />
    </>
  );
}
