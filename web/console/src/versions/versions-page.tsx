// Versions: each version of the project, newest first: whether it runs, was refused and why, what
// it asked a project admin, who approved it and when, and for the one running, the model providers
// it declares with where each one's key stands.
import { Button, LayersGlyph, PageHeader, Panel, Status, Text, Tile } from "@aikuora/ui";
import type { StatusValue } from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement } from "react";

import type { Change, DeployedVersion } from "../api/generated/platform.ts";
import { useProject } from "../project/context.ts";
import type { ModelKeyed } from "../project/model.ts";
import { Shell } from "../project/shell.tsx";
import { capitalized, counted, kindWords, whenWords } from "../project/words.ts";

/** A change as one line: what it adds or changes. */
export function changeWords(change: Change): string {
  if (change.kind === "connector")
    return `Reach ${change.name}${change.host ? ` at ${change.host}` : ""}`;
  if (change.kind === "endpoint")
    return `${change.connector}.${change.name}: ${change.method} ${change.path} (${change.effect})`;
  return `${change.name} uses ${change.uses.join(", ")}`;
}

const KEY_WORDS: Record<ModelKeyed["state"], string> = {
  live: "key entered",
  revoked: "key revoked",
  none: "needs a key",
};

/** A declared model provider as one line: its name, its kind and where its key stands. */
export function providerWords(keyed: ModelKeyed): string {
  const { name, kind } = keyed.target;
  return `${name} (${kindWords(kind)}): ${KEY_WORDS[keyed.state]}`;
}

function Providers({ models }: { models: ModelKeyed[] }): ReactElement {
  return (
    <div className="flex flex-col gap-ui-1">
      <span className="text-meta text-muted">
        Gets its answers from {counted(models.length, "model provider")}
      </span>
      <ul className="m-0 flex list-disc flex-col gap-ui-1 pl-ui-5 font-code text-meta text-muted">
        {models.map((keyed) => (
          <li key={keyed.target.name}>{providerWords(keyed)}</li>
        ))}
      </ul>
    </div>
  );
}

const STATES: Record<string, { status: StatusValue; label: string }> = {
  active: { status: "success", label: "Running" },
  building: { status: "waiting", label: "Building" },
  refused: { status: "failure", label: "Refused" },
};

export function versionState(
  version: DeployedVersion,
  newest: boolean,
): { status: StatusValue; label: string } {
  const state = STATES[version.state] ?? {
    status: "neutral" as const,
    label: capitalized(version.state),
  };
  if (version.state === "active" && !newest) return { status: "neutral", label: "Replaced" };
  return state;
}

function Approval({ version, waits }: { version: DeployedVersion; waits: boolean }): ReactElement {
  const { project } = useProject();
  if (version.approved_at !== null) {
    const who = version.approved_by === project.person.id ? "You" : "Another project admin";
    return (
      <Text size="meta" tone="muted">
        {who} approved it {whenWords(version.approved_at, project.readAt)}.
      </Text>
    );
  }
  if (waits) {
    return (
      <div className="flex flex-wrap items-center gap-ui-3">
        <Status.Root status="waiting">Waits for you</Status.Root>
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
  return (
    <Text size="meta" tone="muted">
      {version.changes.length === 0 ? "It asked nothing new." : "Not approved."}
    </Text>
  );
}

function VersionRow({
  version,
  newest,
  waits,
}: {
  version: DeployedVersion;
  newest: boolean;
  waits: boolean;
}): ReactElement {
  const { project, models } = useProject();
  const state = versionState(version, newest);
  return (
    <li className="flex gap-ui-3 py-ui-4">
      <Tile.Root size="sm" status={state.status === "neutral" ? undefined : state.status}>
        <LayersGlyph />
      </Tile.Root>
      <div className="flex min-w-0 flex-1 flex-col gap-ui-2">
        <div className="flex flex-wrap items-center gap-x-ui-3 gap-y-ui-1">
          <span className="text-nav font-(weight:--ui-weight-medium) text-ink">
            Version {version.version}
          </span>
          <Status.Root status={state.status}>{state.label}</Status.Root>
          <span className="text-meta text-subtle">
            Deployed {whenWords(version.deployed_at, project.readAt)}
          </span>
        </div>
        {version.refusal ? (
          <Text size="meta" tone="muted">
            {version.refusal}
          </Text>
        ) : null}
        {version.changes.length > 0 ? (
          <div className="flex flex-col gap-ui-1">
            <span className="text-meta text-muted">
              {capitalized(counted(version.changes.length, "change"))} for a project admin
            </span>
            <ul className="m-0 flex list-disc flex-col gap-ui-1 pl-ui-5 font-code text-meta text-muted">
              {version.changes.map((change) => (
                <li key={changeWords(change)}>{changeWords(change)}</li>
              ))}
            </ul>
          </div>
        ) : null}
        {newest && models.length > 0 ? <Providers models={models} /> : null}
        <Approval version={version} waits={waits} />
      </div>
    </li>
  );
}

export function VersionsPage(): ReactElement {
  const { project } = useProject();
  const newest = project.versions.find((version) => version.state === "active");
  const waits =
    (project.waiting?.changes.length ?? 0) > 0 ? project.waiting?.version_id : undefined;
  return (
    <Shell section="versions">
      <PageHeader.Root>
        <PageHeader.Title>
          {newest ? `Version ${newest.version} is running.` : "No version runs yet."}
        </PageHeader.Title>
        <PageHeader.Lead>
          Each version the project’s developers deploy waits for a project admin before its AI can
          do anything new.
        </PageHeader.Lead>
      </PageHeader.Root>
      <Panel.Root>
        <Panel.Header>
          <Panel.Title>Versions</Panel.Title>
          <Panel.Meta>Newest first</Panel.Meta>
        </Panel.Header>
        <Panel.Body>
          {project.versions.length === 0 ? (
            <Text tone="muted">Nothing is deployed yet.</Text>
          ) : (
            <ol className="m-0 flex list-none flex-col divide-y divide-rule p-0">
              {project.versions.map((version) => (
                <VersionRow
                  key={version.version_id}
                  version={version}
                  newest={version === newest}
                  waits={version.version_id === waits}
                />
              ))}
            </ol>
          )}
        </Panel.Body>
      </Panel.Root>
    </Shell>
  );
}
