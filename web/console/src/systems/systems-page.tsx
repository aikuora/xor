// Systems: each external system the AI reaches, with what it may do there and the key Xor uses
// for it, and each model provider it gets its answers from, with its own key, as one place; the AI
// itself never holds a key.
import {
  Button,
  KeyCard,
  KeyGlyph,
  LockGlyph,
  PageHeader,
  Panel,
  PenGlyph,
  SearchGlyph,
  Status,
  Text,
} from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement } from "react";

import { useProject } from "../project/context.ts";
import { systemKey } from "../project/model.ts";
import type { Action, System } from "../project/model.ts";
import { ReachMap } from "../project/reach.tsx";
import { Shell } from "../project/shell.tsx";
import { SystemTile } from "../project/tiles.tsx";
import { changes, counted, credentialWords, effectWords } from "../project/words.ts";
import { useEnteredWords } from "../credentials/key-card.tsx";
import { ModelProviders } from "./model-providers.tsx";
import { stateOf } from "./states.ts";

function ActionLine({ action, blocked }: { action: Action; blocked: boolean }): ReactElement {
  const writes = changes(action.endpoint.effect);
  const facts = Object.keys(action.endpoint.facts);
  return (
    <li className="flex gap-ui-3 py-ui-3">
      <span
        className="grid size-ui-5 shrink-0 place-items-center rounded-ui-pill bg-surface-3 text-ink"
        aria-hidden="true"
      >
        {writes ? <PenGlyph /> : <SearchGlyph />}
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-ui-1">
        <div className="flex flex-wrap items-baseline gap-x-ui-2">
          <span
            className={`text-nav font-(weight:--ui-weight-medium) ${blocked ? "text-muted" : "text-ink"}`}
          >
            {action.tool}
          </span>
          <span className="text-meta text-subtle">{effectWords(action.endpoint.effect)}</span>
        </div>
        <p className="m-0 text-meta leading-normal text-muted">
          {facts.length > 0 ? `Sends ${facts.join(", ")}.` : "Sends no values of its own."}
        </p>
      </div>
      {blocked ? (
        <span className="shrink-0 text-meta text-status-bad-ink max-sm:hidden">Blocked</span>
      ) : null}
    </li>
  );
}

function KeySide({ system }: { system: System }): ReactElement {
  const entered = useEnteredWords(systemKey(system));
  const live = system.keyState === "live";
  return (
    <div className="flex flex-col gap-ui-2 border-0 border-solid border-rule bg-surface-sunk p-ui-4 sm:p-ui-5 max-lg:border-t lg:w-xs lg:shrink-0 lg:border-l">
      <span className="flex items-center gap-ui-2 text-meta text-muted">
        {live ? <LockGlyph /> : <KeyGlyph />}
        {credentialWords(system.credential)}
      </span>
      {live ? (
        <>
          <KeyCard.Masked />
          <span className="text-meta leading-normal text-muted">{entered}</span>
        </>
      ) : (
        <>
          <span className="text-nav text-status-bad-ink">No key</span>
          <span className="text-meta leading-normal text-muted">
            {system.keyState === "revoked" ? "Revoked. " : ""}Nothing leaves until one is entered.
          </span>
        </>
      )}
    </div>
  );
}

function SystemCard({ system }: { system: System }): ReactElement {
  const { project } = useProject();
  const state = stateOf(system);
  const blocked = system.keyState !== "live";
  return (
    <section
      className="flex flex-col overflow-hidden rounded-ui-lg bg-surface-1 shadow-ui-1 lg:flex-row"
      aria-label={system.name}
    >
      <div className="flex min-w-0 flex-1 flex-col gap-ui-2 p-ui-4 sm:p-ui-5">
        <div className="flex items-center gap-ui-3">
          <SystemTile name={system.name} size="lg" />
          <div className="flex min-w-0 flex-1 flex-col">
            <Link
              to="/$project/systems/$connector"
              params={{ project: project.id, connector: system.name }}
              className="text-title font-(weight:--ui-weight-medium) text-ink no-underline hover:underline"
            >
              {system.name}
            </Link>
            <span className="truncate text-meta text-muted">
              {system.host ?? "No address approved yet"}
            </span>
          </div>
          <Status.Root status={state.status}>{state.label}</Status.Root>
        </div>
        <ul className="m-0 mt-ui-2 flex list-none flex-col divide-y divide-rule p-0">
          {system.actions.map((action) => (
            <ActionLine key={action.grant} action={action} blocked={blocked} />
          ))}
          {system.waiting.map((action) => (
            <li
              key={`${action.tool}:${action.endpoint.name}`}
              className="flex items-center gap-ui-3 py-ui-3"
            >
              <Status.Mark status="waiting" />
              <div className="flex min-w-0 flex-1 flex-col gap-ui-1">
                <span className="text-nav font-(weight:--ui-weight-medium) text-ink">
                  {action.tool}
                </span>
                <span className="text-meta text-status-wait-ink">
                  Waits for you in version {project.waiting?.version}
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
            </li>
          ))}
        </ul>
      </div>
      <KeySide system={system} />
    </section>
  );
}

export function SystemsPage(): ReactElement {
  const { project, systems } = useProject();
  const reached = systems.filter((system) => system.actions.length > 0).length;
  const title =
    systems.length === 0
      ? `${project.name}’s AI reaches no system yet.`
      : `${project.name}’s AI reaches ${counted(reached, "system")}${reached < systems.length ? ` of ${systems.length}` : ""}.`;
  return (
    <Shell section="systems">
      <PageHeader.Root>
        <PageHeader.Title>{title}</PageHeader.Title>
        <PageHeader.Lead>
          For each one: what the AI may do there, what it sends, and the key Xor uses to reach it;
          then where the AI gets its answers. The AI itself never holds a key.
        </PageHeader.Lead>
      </PageHeader.Root>
      {systems.length > 0 ? (
        <>
          <Panel.Root>
            <Panel.Body>
              <ReachMap name={project.name} systems={systems} project={project.id} />
            </Panel.Body>
          </Panel.Root>
          <div className="flex flex-col gap-ui-4">
            {systems.map((system) => (
              <SystemCard key={system.name} system={system} />
            ))}
          </div>
        </>
      ) : (
        <Text tone="muted">A system shows here once a version asks to reach it.</Text>
      )}
      <ModelProviders />
    </Shell>
  );
}
