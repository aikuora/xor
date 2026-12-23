// Where the browser comes back to, `?act=<id>`, once the person signed in again for an act: an
// approval, a revocation or an app's removal is performed at once; entering a key shows its field;
// adding an app shows its secret.
import { Status, Text } from "@aikuora/ui";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import type { ReactElement } from "react";

import { failure } from "../api/answers.ts";
import { performAct } from "../api/generated/platform.ts";
import { AddingApp } from "../apps/adding-page.tsx";
import { KeyEntryPage } from "../credentials/entry.tsx";
import { keyPageOf } from "../credentials/keyed.ts";
import type { Address } from "../credentials/keyed.ts";
import { performedWords } from "../credentials/performed.ts";
import { useProject } from "../project/context.ts";
import { Focus, Heading } from "../project/focus.tsx";
import { forgetAct, pendingAct } from "./pending.ts";
import type { PendingAct } from "./pending.ts";
import { PerformingPage } from "./performing.tsx";

type Performing = Exclude<PendingAct, { kind: "enter_credential" | "add_app" }>;

const DOING: Record<Performing["kind"], string> = {
  approve_changes: "Approving",
  revoke_credential: "Revoking the key",
  remove_app: "Removing the app",
};

/** Where the act was asked for, and where the browser goes once it is done. */
function placesOf(project: string, act: Performing): { back: Address; done: Address } {
  switch (act.kind) {
    case "approve_changes":
      return {
        back: { to: "/$project/approve", params: { project } },
        done: {
          to: "/$project/approved/$version",
          params: { project, version: String(act.version) },
        },
      };
    case "revoke_credential": {
      const page = keyPageOf(project, act.target);
      return { back: page, done: page };
    }
    case "remove_app": {
      const { issuer, clientId } = act.app;
      const apps = { to: "/$project/apps", params: { project } };
      return {
        back: apps,
        done: { ...apps, search: { done: "removed", issuer, client: clientId } },
      };
    }
  }
}

function Performs({ act }: { act: Performing }): ReactElement {
  const { project, reload } = useProject();
  const navigate = useNavigate();
  const started = useRef(false);
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    const perform = async () => {
      const answer = await performAct(project.id, act.id, {});
      if (answer.status !== 200) throw failure(answer);
      forgetAct(window.sessionStorage, project.id);
      await reload();
      await navigate({ ...placesOf(project.id, act).done, replace: true });
    };
    perform().catch((error: unknown) => setFailed(performedWords(error).failed));
  }, [act, navigate, project.id, reload]);
  const { back } = placesOf(project.id, act);
  return <PerformingPage doing={DOING[act.kind]} failed={failed} back={back} />;
}

function Unknown(): ReactElement {
  const { project } = useProject();
  return (
    <Focus
      context={<span>{project.name}</span>}
      back={{ label: "Back to Overview", to: "/$project", params: { project: project.id } }}
    >
      <Status.Mark status="neutral" size="xl" />
      <Heading lead="It was asked for in another tab, or it was already done. Nothing changed from here.">
        This tab didn’t ask for that
      </Heading>
      <Text tone="muted">Ask again from the console, in this tab.</Text>
    </Focus>
  );
}

export function ActLanding({ id }: { id: string }): ReactElement {
  const { project } = useProject();
  const [act] = useState(() => pendingAct(window.sessionStorage, project.id, id));
  if (act === null) return <Unknown />;
  if (act.kind === "enter_credential") return <KeyEntryPage act={act} />;
  if (act.kind === "add_app") return <AddingApp act={act} />;
  return <Performs act={act} />;
}
