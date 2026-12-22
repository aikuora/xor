// Apps: each provider the project trusts, with the apps whose users sign in there and then talk to
// the project's AI as themselves, who added each and when; adding one or removing one starts here,
// and the act just done is said at the top once the browser is back.
import {
  BanGlyph,
  BrowserGlyph,
  Button,
  CheckGlyph,
  ItemList,
  Notice,
  PageHeader,
  PersonGlyph,
} from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement } from "react";

import { useProject } from "../project/context.ts";
import { Shell } from "../project/shell.tsx";
import { SystemTile } from "../project/tiles.tsx";
import { counted, providerName } from "../project/words.ts";
import { addedWords, appsTitle } from "./apps.ts";
import type { AppAt, Done, TrustedApp, TrustedIssuer } from "./apps.ts";

function DoneNotice({ done }: { done: Done }): ReactElement {
  const provider = providerName(done.app.issuer);
  const words =
    done.kind === "added"
      ? `${done.app.clientId} was added at ${provider}. Its users can sign in to it now.`
      : `${done.app.clientId} was removed. Everyone signed in through it was signed out.`;
  return (
    <Notice.Root status="success" role="status">
      <Notice.Icon>
        <CheckGlyph />
      </Notice.Icon>
      <span className="min-w-0 wrap-anywhere">{words}</span>
    </Notice.Root>
  );
}

function AppRow({
  app,
  issuer,
  onRemove,
}: {
  app: TrustedApp;
  issuer: string;
  onRemove: (app: AppAt) => void;
}): ReactElement {
  const { project } = useProject();
  return (
    <ItemList.Item>
      <ItemList.Mark>
        <BrowserGlyph />
      </ItemList.Mark>
      <ItemList.Content>
        <ItemList.Name mono>{app.clientId}</ItemList.Name>
        <ItemList.Detail>{addedWords(app, project.person.id, project.readAt)}</ItemList.Detail>
      </ItemList.Content>
      <ItemList.Action>
        <Button.Root
          variant="ghost"
          size="sm"
          aria-label={`Remove ${app.clientId}`}
          onClick={() => onRemove({ issuer, clientId: app.clientId })}
        >
          <Button.Icon>
            <BanGlyph />
          </Button.Icon>
          <span className="max-sm:hidden">Remove</span>
        </Button.Root>
      </ItemList.Action>
    </ItemList.Item>
  );
}

function IssuerCard({
  trusted,
  onRemove,
}: {
  trusted: TrustedIssuer;
  onRemove: (app: AppAt) => void;
}): ReactElement {
  const { project } = useProject();
  const provider = providerName(trusted.issuer);
  const add = (
    <Link
      to="/$project/apps/add"
      params={{ project: project.id }}
      search={{ issuer: trusted.issuer }}
    />
  );
  return (
    <section
      className="flex flex-col gap-ui-3 rounded-ui-lg bg-surface-1 p-ui-4 shadow-ui-1 sm:p-ui-5"
      aria-label={provider}
    >
      <div className="flex flex-wrap items-center gap-ui-3">
        <SystemTile name={provider} size="lg" />
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="text-title font-(weight:--ui-weight-medium) text-ink">{provider}</span>
          <span className="font-code text-meta wrap-anywhere text-muted">{trusted.issuer}</span>
        </div>
        <span className="text-meta text-muted max-sm:hidden">
          {counted(trusted.apps.length, "app")}
        </span>
        <Button.Root size="sm" className="max-sm:hidden" nativeButton={false} render={add}>
          Add an app
        </Button.Root>
      </div>
      {trusted.apps.length > 0 ? (
        <ItemList.Root>
          {trusted.apps.map((app) => (
            <AppRow key={app.clientId} app={app} issuer={trusted.issuer} onRemove={onRemove} />
          ))}
        </ItemList.Root>
      ) : (
        <ItemList.Empty icon={<PersonGlyph />}>
          No app signs people in at {provider} yet, so no one who signs in there reaches{" "}
          {project.name}’s AI.
        </ItemList.Empty>
      )}
      <Button.Root block className="sm:hidden" nativeButton={false} render={add}>
        Add an app at {provider}
      </Button.Root>
    </section>
  );
}

export function AppsPage({
  issuers,
  done,
  onRemove,
}: {
  issuers: TrustedIssuer[];
  /** The act the browser came back from, if the list still shows it. */
  done: Done | null;
  onRemove: (app: AppAt) => void;
}): ReactElement {
  const { project } = useProject();
  return (
    <Shell section="apps">
      <PageHeader.Root>
        <PageHeader.Title>{appsTitle(project.name, issuers)}</PageHeader.Title>
        <PageHeader.Lead>
          Whoever signs in to one of these apps talks to {project.name}’s AI as themselves: it acts
          for them alone, and only they approve what it writes. An app is known by its client id at
          a provider {project.name} trusts, and proves it is that app with a secret only its server
          holds.
        </PageHeader.Lead>
      </PageHeader.Root>
      {done ? <DoneNotice done={done} /> : null}
      <div className="flex flex-col gap-ui-4">
        {issuers.map((trusted) => (
          <IssuerCard key={trusted.issuer} trusted={trusted} onRemove={onRemove} />
        ))}
      </div>
    </Shell>
  );
}
