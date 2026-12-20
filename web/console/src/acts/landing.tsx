// Where the browser comes back to, `?act=<id>`, once the person signed in again for an act: an
// approval or a revocation is performed at once; entering a key shows its field.
import { Button, SpinnerGlyph, Status, Text } from "@aikuora/ui";
import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import type { ReactElement } from "react";

import { failure } from "../api/answers.ts";
import { performAct } from "../api/generated/platform.ts";
import { KeyEntryPage } from "../credentials/entry.tsx";
import { performedWords } from "../credentials/performed.ts";
import { useProject } from "../project/context.ts";
import { Focus, Heading } from "../project/focus.tsx";
import { forgetAct, pendingAct } from "./pending.ts";
import type { PendingAct } from "./pending.ts";

type Performing = Exclude<PendingAct, { kind: "enter_credential" }>;

const DOING: Record<Performing["kind"], string> = {
  approve_changes: "Approving",
  revoke_credential: "Revoking the key",
};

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
      if (act.kind === "approve_changes") {
        await navigate({
          to: "/$project/approved/$version",
          params: { project: project.id, version: String(act.version) },
          replace: true,
        });
      } else {
        await navigate({
          to: "/$project/systems/$connector",
          params: { project: project.id, connector: act.connector },
          replace: true,
        });
      }
    };
    perform().catch((error: unknown) => setFailed(performedWords(error).failed));
  }, [act, navigate, project.id, reload]);
  const back: { to: string; params: Record<string, string> } =
    act.kind === "approve_changes"
      ? { to: "/$project/approve", params: { project: project.id } }
      : {
          to: "/$project/systems/$connector",
          params: { project: project.id, connector: act.connector },
        };
  return (
    <Focus context={<span>{project.name}</span>} back={{ label: "Back", ...back }}>
      {failed === null ? (
        <>
          <SpinnerGlyph className="size-ui-6 animate-spin text-muted" />
          <Heading>{DOING[act.kind]}…</Heading>
        </>
      ) : (
        <>
          <Status.Mark status="failure" size="xl" />
          <Heading lead={failed}>It wasn’t done</Heading>
          <div className="flex flex-wrap gap-ui-2">
            <Button.Root nativeButton={false} render={<Link {...back} />}>
              Back, to try again
            </Button.Root>
          </div>
        </>
      )}
    </Focus>
  );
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
  return <Performs act={act} />;
}
