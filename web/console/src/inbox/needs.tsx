// What needs the project admin, one item each with the one action that settles it, leading to its
// own context: the version that waits to its review, a system without a key to its page.
import { ActionItem, Button, LayersGlyph, Tile } from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement } from "react";

import { useProject } from "../project/context.ts";
import type { Need } from "../project/model.ts";
import { SystemTile } from "../project/tiles.tsx";
import { capitalized, counted, listWords, whenWords } from "../project/words.ts";

function ReviewItem({
  need,
  stacked,
}: {
  need: Extract<Need, { kind: "review" }>;
  stacked: boolean;
}): ReactElement {
  const { project } = useProject();
  const deployed = project.versions.find(
    (version) => version.version === need.version,
  )?.deployed_at;
  const reach = need.systems.length > 0 ? ` in ${listWords(need.systems)}` : "";
  return (
    <ActionItem.Root stacked={stacked}>
      <ActionItem.Media>
        <Tile.Root status="waiting">
          <LayersGlyph />
        </Tile.Root>
      </ActionItem.Media>
      <ActionItem.Content>
        <ActionItem.Title>Review what version {need.version} asks</ActionItem.Title>
        <ActionItem.Description>
          {counted(need.changes, "change")} to what the AI may do{reach}. It can’t do any of it
          until you approve.
        </ActionItem.Description>
        <ActionItem.Context>
          <span>Versions</span>
          <span>
            Version {need.version}
            {deployed ? ` · ${capitalized(whenWords(deployed, project.readAt))}` : ""}
          </span>
        </ActionItem.Context>
      </ActionItem.Content>
      <ActionItem.Actions>
        <Button.Root
          variant="primary"
          size="sm"
          render={<Link to="/$project/approve" params={{ project: project.id }} />}
          nativeButton={false}
        >
          Review
        </Button.Root>
      </ActionItem.Actions>
    </ActionItem.Root>
  );
}

function KeyItem({
  need,
  stacked,
}: {
  need: Extract<Need, { kind: "key" }>;
  stacked: boolean;
}): ReactElement {
  const { project } = useProject();
  const why = need.revoked
    ? `Its key was revoked. The AI can’t reach ${need.system} until a new one is entered.`
    : `It is approved, but the AI can’t reach ${need.system} until its key is entered.`;
  return (
    <ActionItem.Root stacked={stacked}>
      <ActionItem.Media>
        <SystemTile name={need.system} status="failure" />
      </ActionItem.Media>
      <ActionItem.Content>
        <ActionItem.Title>{need.system} has no key</ActionItem.Title>
        <ActionItem.Description>{why}</ActionItem.Description>
        <ActionItem.Context>
          <span>Systems</span>
          <span>{need.system}</span>
        </ActionItem.Context>
      </ActionItem.Content>
      <ActionItem.Actions>
        <Button.Root
          size="sm"
          nativeButton={false}
          render={
            <Link
              to="/$project/systems/$connector"
              params={{ project: project.id, connector: need.system }}
            />
          }
        >
          Enter key
        </Button.Root>
      </ActionItem.Actions>
    </ActionItem.Root>
  );
}

export function NeedItem({
  need,
  stacked = false,
}: {
  need: Need;
  stacked?: boolean;
}): ReactElement {
  return need.kind === "review" ? (
    <ReviewItem need={need} stacked={stacked} />
  ) : (
    <KeyItem need={need} stacked={stacked} />
  );
}
