// One model provider's own page: what it is, as the newest version declares it, and its key, which
// a project admin enters, replaces or revokes here; and the page its key is shown on once sealed.
import { Breadcrumbs, Facts, PageHeader, Panel, Status, Text } from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement } from "react";

import { KeySealedPage } from "../credentials/sealed.tsx";
import { useProject } from "../project/context.ts";
import type { ModelKeyed } from "../project/model.ts";
import { Shell } from "../project/shell.tsx";
import { SystemTile } from "../project/tiles.tsx";
import { kindWords, whoseApiWords } from "../project/words.ts";
import { useRevocation } from "../revocations/follow.ts";
import { KeyPanel } from "./key-panel.tsx";
import { providerLeadOf, providerStateOf } from "./states.ts";

/** The declared provider `name`, if the newest version declares it. */
function useProvider(name: string): ModelKeyed | undefined {
  const { models } = useProject();
  return models.find((each) => each.target.name === name);
}

function WhatItIs({ keyed }: { keyed: ModelKeyed }): ReactElement {
  const { kind } = keyed.target;
  const facts = [
    { label: "Its name in the project’s code", value: keyed.target.name, mono: true },
    { label: "Kind", value: kindWords(kind), mono: false },
    { label: "What Xor calls", value: whoseApiWords(kind), mono: false },
    {
      label: "Its key",
      value: `Its own, used for ${keyed.target.name} alone: never for another provider, even of the same kind.`,
      mono: false,
    },
  ];
  return (
    <Panel.Root>
      <Panel.Header>
        <Panel.Title>What it is</Panel.Title>
      </Panel.Header>
      <Panel.Body>
        <Facts.Root layout="table">
          {facts.map((fact) => (
            <Facts.Item key={fact.label}>
              <Facts.Label>{fact.label}</Facts.Label>
              <Facts.Value mono={fact.mono}>{fact.value}</Facts.Value>
            </Facts.Item>
          ))}
        </Facts.Root>
      </Panel.Body>
    </Panel.Root>
  );
}

function ProviderHeader({ keyed }: { keyed: ModelKeyed }): ReactElement {
  const { project } = useProject();
  const revocation = useRevocation(project.id, keyed.state === "revoked" ? keyed.id : null);
  const state = providerStateOf(keyed, revocation);
  const { name } = keyed.target;
  return (
    <div className="flex flex-col gap-ui-4">
      <Breadcrumbs.Root aria-label="Where you are">
        <Breadcrumbs.Item render={<Link to="/$project/systems" params={{ project: project.id }} />}>
          Systems
        </Breadcrumbs.Item>
        <Breadcrumbs.Item>{name}</Breadcrumbs.Item>
      </Breadcrumbs.Root>
      <div className="flex flex-col gap-ui-4 sm:flex-row sm:items-center">
        <SystemTile name={name} size="xl" />
        <PageHeader.Root className="min-w-0 flex-1">
          <PageHeader.Title>{name}</PageHeader.Title>
          <PageHeader.Lead>{providerLeadOf(project.name, keyed)}</PageHeader.Lead>
        </PageHeader.Root>
        <Status.Root status={state.status}>{state.label}</Status.Root>
      </div>
    </div>
  );
}

export function ModelProviderPage({ provider }: { provider: string }): ReactElement {
  const keyed = useProvider(provider);
  if (keyed === undefined) {
    return (
      <Shell section="systems">
        <Text tone="muted">
          This project’s running version declares no model provider called {provider}.
        </Text>
      </Shell>
    );
  }
  return (
    <Shell section="systems">
      <ProviderHeader keyed={keyed} />
      <div className="grid grid-cols-1 gap-ui-5 lg:grid-cols-5">
        <div className="flex min-w-0 flex-col gap-ui-5 max-lg:order-2 lg:col-span-3">
          <WhatItIs keyed={keyed} />
        </div>
        <div className="flex min-w-0 flex-col gap-ui-5 max-lg:order-1 lg:col-span-2">
          <KeyPanel keyed={keyed} />
        </div>
      </div>
    </Shell>
  );
}

export function ModelKeySealedPage({ provider }: { provider: string }): ReactElement | null {
  const keyed = useProvider(provider);
  return keyed === undefined ? null : <KeySealedPage target={keyed.target} />;
}
