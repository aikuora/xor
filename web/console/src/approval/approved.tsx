// What an approval leaves: who approved which version, when and how it was confirmed, and what is
// left before the AI goes live, which is entering each key it still needs.
import { ArrowRightGlyph, Button, CheckGlyph, Facts, Status, Steps } from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import type { ReactElement } from "react";

import { ConfirmItsYou } from "../acts/confirm.tsx";
import type { Asking } from "../acts/confirm.tsx";
import { useProject } from "../project/context.ts";
import { Focus, Heading, Part, You } from "../project/focus.tsx";
import type { System } from "../project/model.ts";
import {
  capitalized,
  credentialWords,
  listWords,
  providerName,
  whenWords,
} from "../project/words.ts";

export function entering(connector: string): Asking {
  return {
    purpose: `To enter ${connector}’s key`,
    request: { kind: "enter_credential", connector },
  };
}

function Receipt({
  who,
  provider,
  at,
  number,
}: {
  who: string;
  provider: string;
  at: string | null;
  number: number;
}): ReactElement {
  const facts = [
    { label: "Approved by", value: who },
    { label: "Confirmed with", value: `${provider}${at ? `, ${at}` : ""}`, confirmed: true },
    { label: "What", value: `Version ${number}` },
    { label: "Recorded", value: "In Versions, with who approved it" },
  ];
  return (
    <div className="rounded-ui-lg bg-surface-1 p-ui-5 shadow-ui-1">
      <Facts.Root className="grid grid-cols-2 gap-x-ui-5 gap-y-ui-4 max-sm:grid-cols-1">
        {facts.map((fact) => (
          <Facts.Item key={fact.label}>
            <Facts.Label>{fact.label}</Facts.Label>
            <Facts.Value className="flex items-center gap-ui-2">
              {fact.confirmed ? <CheckGlyph className="text-status-ok-ink" /> : null}
              {fact.value}
            </Facts.Value>
          </Facts.Item>
        ))}
      </Facts.Root>
    </div>
  );
}

function StepsLeft({
  keyless,
  number,
  at,
}: {
  keyless: System[];
  number: number;
  at: string | null;
}): ReactElement {
  return (
    <Part label={keyless.length === 1 ? "One step left" : "Steps left"}>
      <Steps.Root direction="down">
        <Steps.Item state="done">
          <Steps.Title>Approve what version {number} asks</Steps.Title>
          {at ? <Steps.Detail>{capitalized(at)}</Steps.Detail> : null}
        </Steps.Item>
        {keyless.map((system, index) => (
          <Steps.Item key={system.name} state={index === 0 ? "current" : "todo"}>
            <Steps.Title>
              Enter {system.name}’s {credentialWords(system.credential)}
            </Steps.Title>
            <Steps.Detail>
              Until then, Xor stops every call to {system.name}: it has nothing to open it with.
            </Steps.Detail>
          </Steps.Item>
        ))}
        <Steps.Item state="todo">
          <Steps.Title>The AI goes live</Steps.Title>
        </Steps.Item>
      </Steps.Root>
    </Part>
  );
}

function Decision({
  next,
  overview,
  onEnter,
}: {
  next: System | undefined;
  overview: { to: string; params: Record<string, string> };
  onEnter: (system: System) => void;
}): ReactElement {
  if (next === undefined) {
    return (
      <Button.Root variant="primary" nativeButton={false} render={<Link {...overview} />}>
        Go to Overview
      </Button.Root>
    );
  }
  return (
    <>
      <Button.Root variant="ghost" nativeButton={false} render={<Link {...overview} />}>
        Later
      </Button.Root>
      <Button.Root variant="primary" onClick={() => onEnter(next)}>
        Enter {next.name}’s key
        <Button.Icon>
          <ArrowRightGlyph />
        </Button.Icon>
      </Button.Root>
    </>
  );
}

export function ApprovedPage({ number }: { number: number }): ReactElement {
  const { project, systems } = useProject();
  const [asking, setAsking] = useState<Asking | null>(null);
  const version = project.versions.find((each) => each.version === number);
  const provider = providerName(project.person.issuer);
  const overview = { to: "/$project", params: { project: project.id } };
  const keyless = systems.filter(
    (system) => system.actions.length > 0 && system.keyState !== "live",
  );
  const approvedAt = version?.approved_at ?? null;
  const at = approvedAt === null ? null : whenWords(approvedAt, project.readAt);
  const who = version?.approved_by === project.person.id ? "You" : "Another project admin";
  const live = systems.filter((system) => system.reach === "live").map((system) => system.name);
  const where = live.length > 0 ? ` in ${listWords(live)}` : "";
  return (
    <Focus
      context={<span>{project.name} · Approval</span>}
      back={{ label: "Back to Overview", ...overview }}
      end={<You provider={provider} />}
      decision={
        <Decision
          next={keyless[0]}
          overview={overview}
          onEnter={(system) => setAsking(entering(system.name))}
        />
      }
    >
      <Status.Mark status="success" size="xl" />
      <Heading
        eyebrow={at ? `Approved ${at}` : "Approved"}
        lead="Xor checks every call against what you approved. You can revoke it at any time in Systems."
      >
        {`Approved. Version ${number} may do what it asked${where}.`}
      </Heading>
      <Receipt who={who} provider={provider} at={at} number={number} />
      {keyless.length > 0 ? <StepsLeft keyless={keyless} number={number} at={at} /> : null}
      <ConfirmItsYou asking={asking} onClose={() => setAsking(null)} />
    </Focus>
  );
}
