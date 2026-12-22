// An app once added: its secret, shown this once for the project admin to give to the app's server,
// and where it goes. Xor keeps only its fingerprint, so leaving the page leaves the secret behind.
import {
  ArrowRightGlyph,
  BanGlyph,
  Button,
  LockGlyph,
  OneTimeSecret,
  Statement,
  Status,
} from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement } from "react";

import { useProject } from "../project/context.ts";
import { Focus, Heading, Part, You } from "../project/focus.tsx";
import { providerName } from "../project/words.ts";
import type { AppAt } from "./apps.ts";

function Secret({ app, secret }: { app: AppAt; secret: string }): ReactElement {
  return (
    <OneTimeSecret.Root value={secret}>
      <OneTimeSecret.Value label={`${app.clientId}’s secret`} />
      <OneTimeSecret.Copy copiedNote="It’s on your clipboard. Paste it where the app’s server reads it.">
        Copy secret
      </OneTimeSecret.Copy>
      <OneTimeSecret.Notice>
        Shown only now. Xor keeps only its fingerprint, so no one can see it again, not even you.
      </OneTimeSecret.Notice>
    </OneTimeSecret.Root>
  );
}

function WhereItGoes(): ReactElement {
  return (
    <div className="flex flex-col gap-ui-4">
      <Statement.Root>
        <Statement.Icon>
          <LockGlyph />
        </Statement.Icon>
        <Statement.Title>In the app’s server, and nowhere else.</Statement.Title>
        <Statement.Description>
          Never in the app’s pages, in code that ships to people’s phones, in a repository or in a
          log.
        </Statement.Description>
      </Statement.Root>
      <Statement.Root>
        <Statement.Icon>
          <BanGlyph />
        </Statement.Icon>
        <Statement.Title>If it’s lost or leaked, remove the app and add it again.</Statement.Title>
        <Statement.Description>
          That makes a new secret and signs the app’s users out.
        </Statement.Description>
      </Statement.Root>
    </div>
  );
}

export function AppSecretPage({ app, secret }: { app: AppAt; secret: string }): ReactElement {
  const { project } = useProject();
  const admin = providerName(project.person.issuer);
  const search = { done: "added", issuer: app.issuer, client: app.clientId } as const;
  return (
    <Focus
      context={<span>{project.name} · Apps</span>}
      end={<You provider={admin} />}
      note={
        <>
          <LockGlyph />
          Once you leave this page, the secret can’t be shown again.
        </>
      }
      decision={
        <Button.Root
          variant="primary"
          nativeButton={false}
          render={<Link to="/$project/apps" params={{ project: project.id }} search={search} />}
        >
          Done
          <Button.Icon>
            <ArrowRightGlyph />
          </Button.Icon>
        </Button.Root>
      }
    >
      <Status.Mark status="success" size="xl" />
      <Heading
        eyebrow={`Added at ${providerName(app.issuer)}, after you signed in again`}
        lead="Give its secret to the app’s server now. This is the only time Xor shows it."
      >
        <span className="wrap-anywhere">{app.clientId}</span> can sign people in to {project.name}.
      </Heading>
      <Secret app={app} secret={secret} />
      <Part label="Where the secret goes">
        <WhereItGoes />
      </Part>
    </Focus>
  );
}
