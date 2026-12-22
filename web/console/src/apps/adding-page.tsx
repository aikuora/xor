// Adding an app, once the browser is back from signing in again: performed at once, then its
// secret, shown this once; or, when the platform refuses its client id, the form again with the
// client id and why, since that is only known now.
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import type { ReactElement } from "react";

import { forgetAct } from "../acts/pending.ts";
import { PerformingPage } from "../acts/performing.tsx";
import { performedWords } from "../credentials/performed.ts";
import { useProject } from "../project/context.ts";
import { addApp } from "./adding.ts";
import type { AppAt } from "./apps.ts";
import { AppSecretPage } from "./secret-page.tsx";

type Adding =
  | { kind: "adding" }
  | { kind: "added"; secret: string }
  | { kind: "failed"; words: string };

export function AddingApp({ act }: { act: { id: string; app: AppAt } }): ReactElement {
  const { project } = useProject();
  const navigate = useNavigate();
  const started = useRef(false);
  const [adding, setAdding] = useState<Adding>({ kind: "adding" });
  const { issuer, clientId } = act.app;
  const form = {
    to: "/$project/apps/add",
    params: { project: project.id },
    search: { issuer, client: clientId },
  };
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    addApp(project.id, act.id).then(
      (added) => {
        if ("refused" in added) {
          const search = { issuer, client: clientId, refusal: added.refused };
          void navigate({
            to: "/$project/apps/add",
            params: { project: project.id },
            search,
            replace: true,
          });
          return;
        }
        forgetAct(window.sessionStorage, project.id);
        setAdding({ kind: "added", secret: added.secret });
      },
      (error: unknown) => setAdding({ kind: "failed", words: performedWords(error).failed }),
    );
  }, [act.id, clientId, issuer, navigate, project.id]);
  if (adding.kind === "added") return <AppSecretPage app={act.app} secret={adding.secret} />;
  return (
    <PerformingPage
      doing="Adding the app"
      failed={adding.kind === "failed" ? adding.words : null}
      back={form}
    />
  );
}
