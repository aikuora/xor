// A key once sealed: its card, and where the AI reaches now that it holds it.
import { ArrowRightGlyph, Button, Status } from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement } from "react";

import { useProject } from "../project/context.ts";
import { Focus, Heading, You } from "../project/focus.tsx";
import { ReachMap } from "../project/reach.tsx";
import { providerName, whenWords } from "../project/words.ts";
import { SystemKey, useEnteredWords } from "./key-card.tsx";

export function KeySealedPage({ connector }: { connector: string }): ReactElement | null {
  const { project, systems } = useProject();
  const system = systems.find((each) => each.name === connector);
  const entered = useEnteredWords(system);
  if (system === undefined) return null;
  const overview = { to: "/$project", params: { project: project.id } };
  const at = system.key?.entered_at ? whenWords(system.key.entered_at, project.readAt) : null;
  const live = system.reach === "live";
  return (
    <Focus
      context={
        <span>
          {project.name} · {connector}’s key
        </span>
      }
      back={{ label: "Close", ...overview }}
      end={<You provider={providerName(project.person.issuer)} />}
      decision={
        <Button.Root variant="primary" nativeButton={false} render={<Link {...overview} />}>
          Go to Overview
          <Button.Icon>
            <ArrowRightGlyph />
          </Button.Icon>
        </Button.Root>
      }
    >
      <Status.Mark status="success" size="xl" />
      <Heading
        eyebrow={at ? `Sealed ${at}` : "Sealed"}
        lead={`The next call to ${connector} leaves with this key, added by Xor at the last moment.`}
      >
        {connector}’s key is sealed.{live ? ` ${project.name}’s AI is live there.` : ""}
      </Heading>
      <SystemKey
        system={system}
        state="sealed"
        details={
          <>
            {entered} It can’t be shown again: only replaced, or revoked.
            <br />
            Nothing in this browser kept it. The field was cleared the moment it was sealed.
          </>
        }
      />
      <div className="rounded-ui-lg bg-surface-1 px-ui-4 py-ui-5 shadow-ui-1 sm:px-ui-5">
        <ReachMap
          name={project.name}
          systems={systems}
          project={project.id}
          legend={false}
          focus={connector}
        />
      </div>
    </Focus>
  );
}
