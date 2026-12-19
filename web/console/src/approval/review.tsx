// Reviewing what the newest version asks: for each thing the AI would do, where it goes, what it
// would change, what it sends and the builder's words; then one decision for the whole version,
// after signing in again.
import { Button, KeyGlyph, ShieldCheckGlyph, Statement, Status, Text } from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import type { ReactElement } from "react";

import type { WaitingChanges } from "../api/generated/platform.ts";
import { ConfirmItsYou } from "../acts/confirm.tsx";
import type { Asking } from "../acts/confirm.tsx";
import { useProject } from "../project/context.ts";
import { Focus, Heading, Part, You } from "../project/focus.tsx";
import type { System } from "../project/model.ts";
import {
  capitalized,
  changes,
  counted,
  credentialWords,
  listWords,
  providerName,
  whenWords,
} from "../project/words.ts";
import { BuilderWords, EffectStatement, Passage, Sends, Technical } from "../systems/action.tsx";

/** The question a review asks, in plain words by what the actions do. */
export function questionOf(project: string, systems: System[]): string {
  const names = listWords(systems.map((system) => system.name));
  const changing = systems.some((system) =>
    system.waiting.some((action) => changes(action.endpoint.effect)),
  );
  return `Let ${project}’s AI ${changing ? "change things in" : "look things up in"} ${names}?`;
}

function KeyNote({ system }: { system: System }): ReactElement {
  const kind = credentialWords(system.credential);
  const title =
    system.keyState === "live"
      ? `It uses ${system.name}’s ${kind}, already sealed. Nothing to enter.`
      : `It needs ${system.name}’s ${kind}. You’ll enter it right after approving.`;
  return (
    <Statement.Root>
      <Statement.Icon>
        <KeyGlyph />
      </Statement.Icon>
      <Statement.Title>{title}</Statement.Title>
    </Statement.Root>
  );
}

function SystemReview({
  system,
  waiting,
}: {
  system: System;
  waiting: WaitingChanges;
}): ReactElement {
  const { project } = useProject();
  const version = `${waiting.version} · manifest ${waiting.manifest_hash.slice(0, 8)}`;
  return (
    <section className="flex flex-col gap-ui-6" aria-label={system.name}>
      <div className="rounded-ui-lg bg-surface-1 px-ui-4 py-ui-5 shadow-ui-1 sm:px-ui-5">
        <Passage project={project.name} system={system} />
      </div>
      {system.waiting.map((action) => (
        <div key={`${action.tool}:${action.endpoint.name}`} className="flex flex-col gap-ui-6">
          <Part label={`What ${action.tool} would do`}>
            <div className="flex flex-col gap-ui-4">
              <EffectStatement action={action} project={project.name} />
              <KeyNote system={system} />
            </div>
          </Part>
          <Part label={`What it sends to ${system.name}`}>
            <Sends action={action} />
            <Text size="meta" tone="muted">
              Nothing else leaves {project.name} with this action.
            </Text>
          </Part>
          <Part label="In the developers’ words">
            <BuilderWords description={action.description} />
          </Part>
          <Technical action={action} system={system} version={version} />
        </div>
      ))}
      {system.actions.length > 0 ? (
        <Part label="What stays the same">
          <div className="flex items-center gap-ui-3 rounded-ui-md px-ui-4 py-ui-3 shadow-[inset_0_0_0_1px_var(--ui-rule)]">
            <Status.Mark status="success" />
            <Text size="nav" tone="muted">
              {listWords(system.actions.map((action) => action.tool))}, already approved in{" "}
              {system.name}, keeps working.
            </Text>
          </div>
        </Part>
      ) : null}
    </section>
  );
}

function NothingWaits(): ReactElement {
  const { project } = useProject();
  return (
    <Focus
      context={<span>{project.name} · Approval</span>}
      back={{ label: "Back to Overview", to: "/$project", params: { project: project.id } }}
    >
      <Status.Mark status="success" size="xl" />
      <Heading lead="Every version so far was decided. A new one shows here when it is deployed.">
        Nothing waits for you
      </Heading>
    </Focus>
  );
}

/** The act an approval asks for: the version as shown, with its manifest's hash. */
export function approving(waiting: WaitingChanges): Asking {
  return {
    purpose: "To approve",
    request: {
      kind: "approve_changes",
      version_id: waiting.version_id,
      manifest_hash: waiting.manifest_hash,
    },
  };
}

function Eyebrow({ waiting }: { waiting: WaitingChanges }): ReactElement {
  const { project } = useProject();
  const deployed = project.versions.find(
    (version) => version.version_id === waiting.version_id,
  )?.deployed_at;
  return (
    <>
      <Status.Mark status="waiting" size="sm" />
      {`Version ${waiting.version} asks${deployed ? ` · deployed ${whenWords(deployed, project.readAt)}` : ""}`}
    </>
  );
}

export function ReviewPage(): ReactElement {
  const { project, systems } = useProject();
  const [asking, setAsking] = useState<Asking | null>(null);
  const waiting = project.waiting;
  const asked = systems.filter((system) => system.waiting.length > 0);
  if (waiting === null || waiting.changes.length === 0) return <NothingWaits />;
  const provider = providerName(project.person.issuer);
  const overview = { to: "/$project", params: { project: project.id } };
  const lead = `${capitalized(counted(waiting.changes.length, "change"))} to what the AI may do. It can’t do any of it until you approve.`;
  return (
    <Focus
      context={<span>{project.name} · Approval</span>}
      back={{ label: "Back to Overview", ...overview }}
      end={<You provider={provider} />}
      note={
        <>
          <ShieldCheckGlyph />
          You’ll sign in again with {provider} to confirm it’s you.
        </>
      }
      decision={
        <>
          <Button.Root variant="ghost" nativeButton={false} render={<Link {...overview} />}>
            Not now
          </Button.Root>
          <Button.Root variant="primary" onClick={() => setAsking(approving(waiting))}>
            Approve
          </Button.Root>
        </>
      }
    >
      <Heading eyebrow={<Eyebrow waiting={waiting} />} lead={lead}>
        {questionOf(project.name, asked)}
      </Heading>
      {asked.map((system) => (
        <SystemReview key={system.name} system={system} waiting={waiting} />
      ))}
      <ConfirmItsYou asking={asking} onClose={() => setAsking(null)} />
    </Focus>
  );
}
