// The inbox: a sheet over every section with what needs a project admin, each item leading to its
// own context, and below it what was already done.
import {
  ActionItem,
  Button,
  CloseGlyph,
  Count,
  Dialog,
  KeyGlyph,
  LayersGlyph,
  Text,
  Tile,
} from "@aikuora/ui";
import type { ReactElement } from "react";

import { useProject } from "../project/context.ts";
import type { ProjectData } from "../project/data.ts";
import { capitalized, whenWords } from "../project/words.ts";
import { NeedItem } from "./needs.tsx";

/** What was done, newest first: each approval, and each key entered. */
export interface Done {
  key: string;
  kind: "approval" | "key";
  title: string;
  at: string;
}

/** How many settled things the inbox keeps under what needs the person. */
const DONE_SHOWN = 5;

export function doneOf(project: ProjectData): Done[] {
  const who = (person: string | null) =>
    person === project.person.id ? "You" : "Another project admin";
  const approvals = project.versions.flatMap((version) =>
    version.approved_at === null
      ? []
      : [
          {
            key: `v${version.version}`,
            kind: "approval" as const,
            title: `${who(version.approved_by)} approved version ${version.version}`,
            at: version.approved_at,
          },
        ],
  );
  const keys = project.connectors.flatMap((connector) =>
    connector.state === "live" && connector.entered_at !== null
      ? [
          {
            key: `k${connector.connector}`,
            kind: "key" as const,
            title: `${who(connector.entered_by)} entered ${connector.connector}’s key`,
            at: connector.entered_at,
          },
        ]
      : [],
  );
  return [...approvals, ...keys].sort((a, b) => b.at.localeCompare(a.at)).slice(0, DONE_SHOWN);
}

function DoneItem({ done }: { done: Done }): ReactElement {
  const { project } = useProject();
  return (
    <ActionItem.Root done>
      <ActionItem.Media>
        <Tile.Root look="outline">
          {done.kind === "approval" ? <LayersGlyph /> : <KeyGlyph />}
        </Tile.Root>
      </ActionItem.Media>
      <ActionItem.Content>
        <ActionItem.Title>{done.title}</ActionItem.Title>
        <ActionItem.Context>
          <span>{capitalized(whenWords(done.at, project.readAt))}</span>
        </ActionItem.Context>
      </ActionItem.Content>
    </ActionItem.Root>
  );
}

function NeedsYou(): ReactElement {
  const { needs } = useProject();
  return (
    <section className="flex flex-col gap-ui-2">
      <h3 className="m-0 text-meta font-(weight:--ui-weight-medium) text-muted">Needs you</h3>
      {needs.length === 0 ? (
        <Text size="nav" tone="muted">
          Nothing needs you now.
        </Text>
      ) : (
        <div className="flex flex-col divide-y divide-rule rounded-ui-lg bg-surface-2 px-ui-4 shadow-ui-1 [&>*]:py-ui-4">
          {needs.map((need) => (
            <NeedItem key={need.kind === "review" ? "review" : need.system} need={need} stacked />
          ))}
        </div>
      )}
    </section>
  );
}

function AlreadyDone(): ReactElement | null {
  const { project } = useProject();
  const done = doneOf(project);
  if (done.length === 0) return null;
  return (
    <section className="flex flex-col gap-ui-2">
      <h3 className="m-0 text-meta font-(weight:--ui-weight-medium) text-muted">Done</h3>
      <div className="flex flex-col gap-ui-4 px-ui-1">
        {done.map((item) => (
          <DoneItem key={item.key} done={item} />
        ))}
      </div>
    </section>
  );
}

export function Inbox({
  open,
  onOpenChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}): ReactElement {
  const { project, needs } = useProject();
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <Dialog.Popup placement="side">
        <Dialog.Header>
          <Dialog.Title size="lg">Inbox</Dialog.Title>
          {needs.length > 0 ? <Count.Root attention>{needs.length}</Count.Root> : null}
          <Dialog.Close
            render={<Button.Root variant="ghost" size="sm" square className="ml-auto" />}
            aria-label="Close the inbox"
          >
            <CloseGlyph />
          </Dialog.Close>
        </Dialog.Header>
        <Dialog.Body className="flex flex-col gap-ui-6">
          <NeedsYou />
          <AlreadyDone />
        </Dialog.Body>
        <Dialog.Footer>
          <Text size="meta" tone="muted">
            Only what needs a project admin of {project.name}.
          </Text>
        </Dialog.Footer>
      </Dialog.Popup>
    </Dialog.Root>
  );
}
