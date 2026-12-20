// Signing in to the console: through an invitation, the first time; or as a project admin who
// already is one; and the page a refused sign-in comes back to.
import {
  AlertGlyph,
  ArrowRightGlyph,
  Button,
  KeyGlyph,
  PulseGlyph,
  ShieldCheckGlyph,
  Statement,
  Status,
  Text,
  Tile,
} from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import type { ReactElement, ReactNode } from "react";

import { Focus, Heading } from "../project/focus.tsx";
import { GateTile } from "../project/tiles.tsx";
import { signInWith } from "../project/words.ts";
import { refusalOf } from "./refusals.ts";
import type { Reason } from "./refusals.ts";
import { providersOf, signIn } from "./sign-in.ts";

type Providers =
  | { kind: "loading" }
  | { kind: "ready"; issuers: string[] }
  | { kind: "failed"; message: string };

function useProviders(project: string): Providers {
  const [providers, setProviders] = useState<Providers>({ kind: "loading" });
  useEffect(() => {
    let current = true;
    providersOf(project).then(
      (issuers) => current && setProviders({ kind: "ready", issuers }),
      (error: unknown) =>
        current &&
        setProviders({
          kind: "failed",
          message: String(error instanceof Error ? error.message : error),
        }),
    );
    return () => {
      current = false;
    };
  }, [project]);
  return providers;
}

/** One button per provider of the project; each starts its sign-in. */
function SignInButtons({
  project,
  invitation,
  note,
}: {
  project: string;
  invitation?: string;
  note: ReactNode;
}): ReactElement {
  const providers = useProviders(project);
  const [failed, setFailed] = useState<string | null>(null);
  const start = (issuer: string) => {
    setFailed(null);
    signIn(project, issuer, invitation).catch((error: unknown) =>
      setFailed(error instanceof Error ? error.message : String(error)),
    );
  };
  return (
    <div className="flex flex-col gap-ui-3 rounded-ui-lg bg-surface-1 p-ui-5 shadow-ui-1">
      {providers.kind === "ready"
        ? providers.issuers.map((issuer, index) => (
            <Button.Root
              key={issuer}
              variant={index === 0 ? "primary" : "secondary"}
              size="lg"
              block
              onClick={() => start(issuer)}
            >
              {signInWith(issuer)}
              <Button.Icon>
                <ArrowRightGlyph />
              </Button.Icon>
            </Button.Root>
          ))
        : null}
      {providers.kind === "loading" ? (
        <Button.Root size="lg" block loading disabled aria-label="Loading the sign-in" />
      ) : null}
      {providers.kind === "failed" ? (
        <Text tone="muted">This project can’t be signed in to now: {providers.message}</Text>
      ) : null}
      {failed ? (
        <Text size="meta" role="alert">
          The sign-in couldn’t start: {failed}
        </Text>
      ) : null}
      <p className="m-0 text-center text-meta leading-normal text-balance text-muted">{note}</p>
    </div>
  );
}

function Pair(): ReactElement {
  return (
    <div className="flex items-center gap-ui-3">
      <GateTile size="lg" />
      <span className="h-px w-ui-6 bg-rule-strong" />
      <Tile.Root size="lg">
        <ShieldCheckGlyph />
      </Tile.Root>
    </div>
  );
}

export function InvitationPage({
  project,
  token,
}: {
  project: string;
  token: string;
}): ReactElement {
  return (
    <Focus context={<span>Xor console</span>} narrow>
      <Pair />
      <Heading
        eyebrow="Invitation"
        lead="You were named the project admin of a project. Here you govern what its AI does outside it."
      >
        You’re invited to administer a project
      </Heading>
      <div className="flex flex-col gap-ui-4">
        <Statement.Root>
          <Statement.Icon>
            <ShieldCheckGlyph />
          </Statement.Icon>
          <Statement.Title>Decide what the AI may do</Statement.Title>
          <Statement.Description>
            Each new version waits for you before its AI can do anything new.
          </Statement.Description>
        </Statement.Root>
        <Statement.Root>
          <Statement.Icon>
            <KeyGlyph />
          </Statement.Icon>
          <Statement.Title>Hold the keys to the systems it reaches</Statement.Title>
          <Statement.Description>
            You give them sealed. The AI and the project’s developers never see them.
          </Statement.Description>
        </Statement.Root>
        <Statement.Root>
          <Statement.Icon>
            <PulseGlyph />
          </Statement.Icon>
          <Statement.Title>Take back what you gave</Statement.Title>
          <Statement.Description>
            Revoke an action or a key at any time, and see when it is done.
          </Statement.Description>
        </Statement.Root>
      </div>
      <SignInButtons
        project={project}
        invitation={token}
        note="This invitation works once, for one person."
      />
      <p className="m-0 text-meta leading-relaxed text-subtle">
        Signing in makes you an admin of this project only. Other projects have their own admins,
        and the project’s developers can’t take this role from you.
      </p>
    </Focus>
  );
}

export function SignInPage({ project }: { project: string }): ReactElement {
  return (
    <Focus context={<span>Xor console</span>} narrow>
      <Pair />
      <Heading lead="Only the project’s admins sign in here. Signing in opens this project only.">
        Sign in to the project’s console
      </Heading>
      <SignInButtons project={project} note="Use the account you were invited with." />
    </Focus>
  );
}

export function RefusedPage({
  project,
  reason,
}: {
  project: string;
  reason: Reason;
}): ReactElement {
  const refusal = refusalOf(reason);
  return (
    <Focus context={<span>Xor console</span>} narrow>
      <Status.Mark status="failure" size="xl" />
      <Heading eyebrow={refusal.eyebrow} lead={refusal.lead}>
        {refusal.title}
      </Heading>
      <Statement.Root>
        <Statement.Icon>
          <AlertGlyph />
        </Statement.Icon>
        <Statement.Title>{refusal.next}</Statement.Title>
        <Statement.Description>{refusal.nextDetail}</Statement.Description>
      </Statement.Root>
      <div className="flex flex-wrap gap-ui-2">
        <Button.Root
          nativeButton={false}
          render={<Link to="/$project" params={{ project }} search={{}} />}
        >
          {refusal.retry === "console"
            ? "Back to the console"
            : reason === "not-admin"
              ? "Sign in with another account"
              : "Sign in again"}
        </Button.Root>
      </div>
    </Focus>
  );
}
