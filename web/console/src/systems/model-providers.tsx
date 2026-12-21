// The model providers the newest version declares, beside the systems: each by its name, with its
// kind and where its own key stands, a revocation followed until it is confirmed.
import { KeyCard, Panel, Status, Text } from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement } from "react";

import { useEnteredWords } from "../credentials/key-card.tsx";
import { useProject } from "../project/context.ts";
import type { Keyed, ModelKeyed } from "../project/model.ts";
import { SystemTile } from "../project/tiles.tsx";
import { apiWords, counted, kindWords } from "../project/words.ts";
import { useRevocation } from "../revocations/follow.ts";
import { providerStateOf } from "./states.ts";

/** What a provider's row says of its key, under its name. */
function keyWords(keyed: Keyed, entered: string, confirmed: boolean): string {
  if (keyed.state === "live") return entered;
  if (keyed.state === "none") {
    return `Nothing leaves for ${keyed.target.name} until a project admin enters its key.`;
  }
  return confirmed
    ? "Revoked. Nothing leaves until a new one is entered."
    : "Being revoked. Xor no longer sends anything with it.";
}

export function ProviderRow({ keyed }: { keyed: ModelKeyed }): ReactElement {
  const { project } = useProject();
  const revocation = useRevocation(project.id, keyed.state === "revoked" ? keyed.id : null);
  const state = providerStateOf(keyed, revocation);
  const entered = useEnteredWords(keyed);
  const { name, kind } = keyed.target;
  return (
    <li className="flex flex-col gap-ui-3 py-ui-4 sm:flex-row sm:items-center">
      <div className="flex min-w-0 flex-1 items-center gap-ui-3">
        <SystemTile name={name} size="lg" />
        <div className="flex min-w-0 flex-1 flex-col gap-ui-1">
          <Link
            to="/$project/models/$provider"
            params={{ project: project.id, provider: name }}
            className="text-title font-(weight:--ui-weight-medium) text-ink no-underline hover:underline"
          >
            {name}
          </Link>
          <span className="text-meta text-muted">{`${kindWords(kind)} · ${apiWords(kind)}`}</span>
        </div>
        <Status.Root status={state.status}>{state.label}</Status.Root>
      </div>
      <div className="flex min-w-0 flex-col gap-ui-1 sm:w-xs sm:shrink-0">
        <span className="text-meta text-muted">{keyed.words}</span>
        {keyed.state === "live" ? <KeyCard.Masked /> : null}
        <span className="text-meta leading-normal text-muted">
          {keyWords(keyed, entered, revocation === "confirmed")}
        </span>
      </div>
    </li>
  );
}

export function ModelProviders(): ReactElement | null {
  const { models } = useProject();
  if (models.length === 0) return null;
  return (
    <Panel.Root>
      <Panel.Header>
        <Panel.Title>Model providers</Panel.Title>
        <Panel.Meta>{counted(models.length, "key")}</Panel.Meta>
      </Panel.Header>
      <Panel.Body className="flex flex-col gap-ui-2">
        <Text size="nav" tone="muted">
          Where the AI gets its answers. Each provider the running version declares has a key of its
          own, used for it alone, even beside another of the same kind.
        </Text>
        <ul className="m-0 flex list-none flex-col divide-y divide-rule p-0">
          {models.map((keyed) => (
            <ProviderRow key={keyed.target.name} keyed={keyed} />
          ))}
        </ul>
      </Panel.Body>
    </Panel.Root>
  );
}
