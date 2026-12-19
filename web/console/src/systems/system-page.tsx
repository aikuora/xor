// One system's own page: what the AI may do there and what waits, each with what it sends and the
// builder's words, and its key, which a project admin enters, replaces or revokes here.
import {
  Breadcrumbs,
  Button,
  KeyGlyph,
  Menu,
  MoreGlyph,
  Notice,
  Panel,
  Status,
  Text,
} from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import type { ReactElement } from "react";

import { useProject } from "../project/context.ts";
import type { Action, System } from "../project/model.ts";
import { Shell } from "../project/shell.tsx";
import { SystemTile } from "../project/tiles.tsx";
import { counted, effectWords } from "../project/words.ts";
import { RevokeActionDialog } from "../revocations/revoke-action.tsx";
import { RevokedActions } from "../revocations/revoked-actions.tsx";
import { BuilderWords, Sends, Technical } from "./action.tsx";
import { KeyPanel } from "./key-panel.tsx";
import { leadOf, stateOf } from "./states.ts";

function ApprovedAction({
  action,
  system,
  onRevoke,
}: {
  action: Action;
  system: System;
  onRevoke: () => void;
}): ReactElement {
  const blocked = system.keyState !== "live";
  return (
    <div className="flex flex-col gap-ui-4 border-0 border-b border-solid border-rule pb-ui-5 last:border-b-0 last:pb-0">
      <div className="flex items-start gap-ui-3">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <span className="text-title font-(weight:--ui-weight-medium) text-ink">
            {action.tool}
          </span>
          <span className="text-meta text-muted">
            {effectWords(action.endpoint.effect)} · {action.endpoint.connector}.
            {action.endpoint.name}
          </span>
        </div>
        <Menu.Root>
          <Menu.Trigger
            render={
              <Button.Root
                variant="ghost"
                size="sm"
                square
                aria-label={`More for ${action.tool}`}
              />
            }
          >
            <MoreGlyph />
          </Menu.Trigger>
          <Menu.Popup align="end">
            <Menu.Item onClick={onRevoke}>Revoke this action…</Menu.Item>
          </Menu.Popup>
        </Menu.Root>
      </div>
      {blocked ? (
        <Notice.Root status="failure">
          <Notice.Icon>
            <KeyGlyph />
          </Notice.Icon>
          Still approved, but blocked: Xor has no key to send it with.
        </Notice.Root>
      ) : null}
      <div className="flex flex-col gap-ui-2">
        <span className="text-meta text-muted">What it sends to {system.name}</span>
        <Sends action={action} />
      </div>
      <BuilderWords description={action.description} />
      <Technical action={action} system={system} />
    </div>
  );
}

function WaitingAction({ action }: { action: Action }): ReactElement {
  const { project } = useProject();
  return (
    <div className="flex items-center gap-ui-3 rounded-ui-md px-ui-4 py-ui-3 shadow-[inset_0_0_0_1px_var(--ui-rule)]">
      <Status.Mark status="waiting" />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <span className="text-nav font-(weight:--ui-weight-medium) text-ink">{action.tool}</span>
        <span className="text-meta text-status-wait-ink">
          New in version {project.waiting?.version} · waits for you
        </span>
      </div>
      <Button.Root
        variant="primary"
        size="sm"
        nativeButton={false}
        render={<Link to="/$project/approve" params={{ project: project.id }} />}
      >
        Review
      </Button.Root>
    </div>
  );
}

function Actions({ system }: { system: System }): ReactElement {
  const [revoking, setRevoking] = useState<Action | null>(null);
  const count = system.actions.length + system.waiting.length;
  return (
    <Panel.Root>
      <Panel.Header>
        <Panel.Title>What the AI may do here</Panel.Title>
        <Panel.Meta>{counted(count, "action")}</Panel.Meta>
      </Panel.Header>
      <Panel.Body className="flex flex-col gap-ui-5">
        {count === 0 ? (
          <Text size="nav" tone="muted">
            Nothing is approved here. A new version has to ask for it first.
          </Text>
        ) : null}
        {system.actions.map((action) => (
          <ApprovedAction
            key={action.grant}
            action={action}
            system={system}
            onRevoke={() => setRevoking(action)}
          />
        ))}
        {system.waiting.map((action) => (
          <WaitingAction key={`${action.tool}:${action.endpoint.name}`} action={action} />
        ))}
      </Panel.Body>
      <RevokeActionDialog action={revoking} onClose={() => setRevoking(null)} />
    </Panel.Root>
  );
}

export function SystemPage({ connector }: { connector: string }): ReactElement {
  const { project, systems } = useProject();
  const system = systems.find((each) => each.name === connector);
  if (system === undefined) {
    return (
      <Shell section="systems">
        <Text tone="muted">This project’s AI doesn’t reach a system called {connector}.</Text>
      </Shell>
    );
  }
  const state = stateOf(system);
  return (
    <Shell section="systems">
      <div className="flex flex-col gap-ui-4">
        <Breadcrumbs.Root aria-label="Where you are">
          <Breadcrumbs.Item
            render={<Link to="/$project/systems" params={{ project: project.id }} />}
          >
            Systems
          </Breadcrumbs.Item>
          <Breadcrumbs.Item>{system.name}</Breadcrumbs.Item>
        </Breadcrumbs.Root>
        <div className="flex flex-col gap-ui-4 sm:flex-row sm:items-center">
          <SystemTile name={system.name} size="xl" />
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            <h1 className="m-0 text-[30px] leading-[1.1] font-(weight:--ui-weight-display) tracking-(--ui-tracking-heading) text-ink md:text-[34px]">
              {system.name}
            </h1>
            <p className="m-0 text-body text-muted">{leadOf(project.name, system)}</p>
          </div>
          <Status.Root status={state.status}>{state.label}</Status.Root>
        </div>
      </div>
      <RevokedActions connector={system.name} />
      <div className="grid grid-cols-1 gap-ui-5 lg:grid-cols-[1.5fr_1fr]">
        <div className="flex min-w-0 flex-col gap-ui-5 max-lg:order-2">
          <Actions system={system} />
        </div>
        <div className="flex min-w-0 flex-col gap-ui-5 max-lg:order-1">
          <KeyPanel system={system} />
        </div>
      </div>
    </Shell>
  );
}
