// Overview: the project at a glance, in its moments: nothing deployed yet, the first visit with
// nothing approved, a day when something needs the project admin, and a normal day.
import {
  ArrowRightGlyph,
  Button,
  Facts,
  LayersGlyph,
  PageHeader,
  Panel,
  Stat,
  Status,
  Steps,
  Text,
  Tile,
} from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement, ReactNode } from "react";

import { NeedItem } from "../inbox/needs.tsx";
import { useProject } from "../project/context.ts";
import { ReachMap } from "../project/reach.tsx";
import { Shell } from "../project/shell.tsx";
import {
  capitalized,
  counted,
  credentialWords,
  listWords,
  providerName,
  todayWords,
} from "../project/words.ts";
import { firstWords, needsWords, normalWords, versionWords, waitingWords } from "./words.ts";
import type { Headline } from "./words.ts";

function Reach({
  title,
  meta,
  legend = true,
}: {
  title: string;
  meta: string;
  legend?: boolean;
}): ReactElement {
  const { project, systems } = useProject();
  return (
    <Panel.Root>
      <Panel.Header>
        <Panel.Title>{title}</Panel.Title>
        <Panel.Meta>{meta}</Panel.Meta>
        <Panel.Link render={<Link to="/$project/systems" params={{ project: project.id }} />}>
          Systems
        </Panel.Link>
      </Panel.Header>
      <Panel.Body>
        <ReachMap name={project.name} systems={systems} project={project.id} legend={legend} />
      </Panel.Body>
    </Panel.Root>
  );
}

function Health(): ReactElement {
  const { systems, needs } = useProject();
  const live = systems.filter((system) => system.reach === "live");
  const approved = systems.reduce((sum, system) => sum + system.actions.length, 0);
  return (
    <Panel.Root>
      <Panel.Body className="grid grid-cols-1 gap-ui-5 sm:grid-cols-3 sm:gap-0 sm:divide-x sm:divide-rule sm:[&>*]:px-ui-5 sm:[&>*:first-child]:pl-0 sm:[&>*:last-child]:pr-0">
        <Stat.Root>
          <Stat.Label>Systems</Stat.Label>
          <Stat.Value>
            {live.length}
            <Stat.Unit>of {systems.length} fully live</Stat.Unit>
          </Stat.Value>
          <span className="mt-ui-1 flex gap-ui-1">
            {systems.map((system) => (
              <Status.Mark
                key={system.name}
                size="sm"
                status={
                  system.reach === "live"
                    ? "success"
                    : system.reach === "blocked"
                      ? "failure"
                      : "waiting"
                }
                label={`${system.name}: ${system.reach}`}
              />
            ))}
          </span>
        </Stat.Root>
        <Stat.Root>
          <Stat.Label>Approved actions</Stat.Label>
          <Stat.Value>{approved}</Stat.Value>
          <Stat.Detail>What the AI may do, across every system</Stat.Detail>
        </Stat.Root>
        <Stat.Root>
          <Stat.Label>Waiting for you</Stat.Label>
          <Stat.Value>{needs.length}</Stat.Value>
          <Stat.Detail>{waitingWords(needs)}</Stat.Detail>
        </Stat.Root>
      </Panel.Body>
    </Panel.Root>
  );
}

function VersionLine(): ReactElement {
  const { project } = useProject();
  const words = versionWords(project);
  return (
    <div className="flex min-w-0 flex-col gap-ui-1">
      <span className="text-nav text-ink">{words.title}</span>
      {words.waits ? (
        <Status.Root status="waiting" className="mt-ui-1">
          {words.detail}
        </Status.Root>
      ) : (
        <span className="text-meta leading-snug text-muted">{words.detail}</span>
      )}
    </div>
  );
}

function VersionPanel(): ReactElement {
  const { project } = useProject();
  return (
    <Panel.Root>
      <Panel.Header>
        <Panel.Title>Version</Panel.Title>
        <Panel.Link render={<Link to="/$project/versions" params={{ project: project.id }} />}>
          Versions
        </Panel.Link>
      </Panel.Header>
      <Panel.Body>
        <div className="flex items-start gap-ui-3">
          <Tile.Root size="sm">
            <LayersGlyph />
          </Tile.Root>
          <VersionLine />
        </div>
      </Panel.Body>
    </Panel.Root>
  );
}

function ThisProject(): ReactElement {
  const { project } = useProject();
  return (
    <Panel.Root>
      <Panel.Header>
        <Panel.Title>This project</Panel.Title>
      </Panel.Header>
      <Panel.Body>
        <Facts.Root>
          <Facts.Item>
            <Facts.Label>Project admins</Facts.Label>
            <Facts.Value>You</Facts.Value>
          </Facts.Item>
          <Facts.Item>
            <Facts.Label>Sign-in</Facts.Label>
            <Facts.Value>{providerName(project.person.issuer)}</Facts.Value>
          </Facts.Item>
          <Facts.Item>
            <Facts.Label>Versions</Facts.Label>
            <Facts.Value>{project.versions.length}</Facts.Value>
          </Facts.Item>
        </Facts.Root>
      </Panel.Body>
    </Panel.Root>
  );
}

function StepsToLive(): ReactElement {
  const { project, systems } = useProject();
  const asked = systems.filter((system) => system.waiting.length > 0);
  const actions = asked.reduce((sum, system) => sum + system.waiting.length, 0);
  return (
    <Steps.Root>
      <Steps.Item state="current">
        <Steps.Title>Review what version {project.waiting?.version} asks</Steps.Title>
        <Steps.Detail>{`${capitalized(counted(actions, "action"))} in ${listWords(asked.map((system) => system.name))}.`}</Steps.Detail>
        <Steps.Action>
          <Button.Root
            variant="primary"
            size="sm"
            nativeButton={false}
            render={<Link to="/$project/approve" params={{ project: project.id }} />}
          >
            Review
            <Button.Icon>
              <ArrowRightGlyph />
            </Button.Icon>
          </Button.Root>
        </Steps.Action>
      </Steps.Item>
      {asked.map((system) => (
        <Steps.Item key={system.name} state="todo">
          <Steps.Title>
            Enter {system.name}’s {credentialWords(system.credential)}
          </Steps.Title>
          <Steps.Detail>Sealed in your browser. Nobody sees it again.</Steps.Detail>
        </Steps.Item>
      ))}
      <Steps.Item state="todo">
        <Steps.Title>The AI goes live</Steps.Title>
        <Steps.Detail>Each call still goes through Xor, which checks it is allowed.</Steps.Detail>
      </Steps.Item>
    </Steps.Root>
  );
}

function Head({ eyebrow, words }: { eyebrow: ReactNode; words: Headline }): ReactElement {
  return (
    <PageHeader.Root>
      <PageHeader.Eyebrow>{eyebrow}</PageHeader.Eyebrow>
      <PageHeader.Title>{words.title}</PageHeader.Title>
      <PageHeader.Lead>{words.lead}</PageHeader.Lead>
    </PageHeader.Root>
  );
}

function First(): ReactElement {
  const { project, systems } = useProject();
  const words = firstWords(project, systems, project.readAt);
  return (
    <>
      <Head eyebrow={`Welcome · ${todayWords(project.readAt)}`} words={words} />
      <Panel.Root>
        <Panel.Header>
          <Panel.Title>Steps to go live</Panel.Title>
          <Panel.Meta>About 2 minutes</Panel.Meta>
        </Panel.Header>
        <Panel.Body>
          <StepsToLive />
        </Panel.Body>
      </Panel.Root>
      <Reach title="Where the AI will reach" meta="Once you approve" legend={false} />
      <ThisProject />
    </>
  );
}

function Needs(): ReactElement {
  const { project, systems, needs } = useProject();
  const words = needsWords(project, systems, needs);
  return (
    <>
      <Head
        eyebrow={
          <>
            <Status.Mark status="waiting" size="sm" />
            {todayWords(project.readAt)}
          </>
        }
        words={words}
      />
      <Panel.Root>
        <Panel.Header>
          <Panel.Title>Needs you</Panel.Title>
          <Panel.Meta>{needs.length}</Panel.Meta>
        </Panel.Header>
        <Panel.Body className="flex flex-col divide-y divide-rule pt-ui-1 [&>*]:py-ui-4 [&>*:first-child]:pt-ui-2 [&>*:last-child]:pb-0">
          {needs.map((need) => (
            <NeedItem key={need.kind === "review" ? "review" : need.system} need={need} />
          ))}
        </Panel.Body>
      </Panel.Root>
      <Health />
      <Reach title="Where the AI reaches" meta="Every call passes through Xor" />
      <VersionPanel />
    </>
  );
}

function Normal(): ReactElement {
  const { project, systems } = useProject();
  const words = normalWords(project, systems);
  return (
    <>
      <Head
        eyebrow={
          <>
            <Status.Mark status="success" size="sm" live />
            {`Live · version ${project.waiting?.version ?? ""} · ${todayWords(project.readAt)}`}
          </>
        }
        words={words}
      />
      <Health />
      <Reach title="Where the AI reaches" meta="Every call passes through Xor" />
      <VersionPanel />
    </>
  );
}

function Empty(): ReactElement {
  const { project } = useProject();
  const words = {
    title: `Nothing of ${project.name} is deployed yet.`,
    lead: "When the project’s developers deploy its first version, what it asks shows here for you to review.",
  };
  return (
    <>
      <Head eyebrow={`Welcome · ${todayWords(project.readAt)}`} words={words} />
      <Text tone="muted">Nothing can happen until a version is deployed and you approve it.</Text>
    </>
  );
}

const MOMENTS = { empty: Empty, first: First, needs: Needs, normal: Normal };

export function OverviewPage(): ReactElement {
  const { moment } = useProject();
  const Moment = MOMENTS[moment];
  return (
    <Shell section="overview">
      <Moment />
    </Shell>
  );
}
