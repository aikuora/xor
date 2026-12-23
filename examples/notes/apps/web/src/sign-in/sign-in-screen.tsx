// Signing in, or in again once signed out or once a sign-in failed or found the provider out of
// reach: at the provider the project trusts, which the app's server leads to, with what the
// assistant may do once it acts for the person.
import {
  ArrowRightGlyph,
  Button,
  PageHeader,
  PenGlyph,
  SearchGlyph,
  Statement,
  Status,
} from "@aikuora/ui";
import type { ReactElement } from "react";

import { NotesBar } from "../notes-bar.tsx";

/** Why the person is asked to sign in again: they signed out, or the last sign-in did not finish. */
export type Again = "signed_out" | "failed" | "unavailable";

interface Words {
  readonly eyebrow?: { readonly status: "success" | "failure"; readonly text: string };
  readonly title: string;
  readonly lead: string;
  readonly button: string;
}

function wordsOf(provider: string, again?: Again): Words {
  switch (again) {
    case undefined:
      return {
        title: "Sign in to keep your notes",
        lead: "The assistant keeps your notes and acts as you: what it does, it does for you alone.",
        button: `Continue with ${provider}`,
      };
    case "signed_out":
      return {
        eyebrow: { status: "success", text: "You signed out" },
        title: "Sign in again to talk to your assistant",
        lead: "While you’re signed out, it can’t act for you or see your notes.",
        button: `Continue with ${provider}`,
      };
    case "failed":
      return {
        eyebrow: { status: "failure", text: "Sign-in failed" },
        title: "You aren’t signed in",
        lead: `${provider} didn’t confirm who you are, so the assistant can’t act for you yet.`,
        button: `Try again with ${provider}`,
      };
    case "unavailable":
      return {
        eyebrow: { status: "failure", text: `${provider} can’t be reached` },
        title: "You can’t sign in right now",
        lead: `The app couldn’t reach ${provider}, where you sign in. Try again in a moment.`,
        button: `Try again with ${provider}`,
      };
  }
}

function WhatItDoes(): ReactElement {
  return (
    <div className="flex flex-col gap-ui-4">
      <Statement.Root>
        <Statement.Icon>
          <PenGlyph />
        </Statement.Icon>
        <Statement.Title>It adds a note only once you approve it.</Statement.Title>
        <Statement.Description>
          You see exactly what it would send first, and only you can say yes.
        </Statement.Description>
      </Statement.Root>
      <Statement.Root>
        <Statement.Icon>
          <SearchGlyph />
        </Statement.Icon>
        <Statement.Title>It lists your notes right away.</Statement.Title>
        <Statement.Description>Reading them changes nothing.</Statement.Description>
      </Statement.Root>
    </div>
  );
}

export function SignInScreen({
  provider,
  signIn,
  signedOut = false,
  again,
}: {
  /** The provider's name, as on its button: "Google". */
  provider: string;
  /** The app server's address that starts the sign-in. */
  signIn: string;
  signedOut?: boolean;
  /** Why the person signs in again, when they do; `signedOut` says the same as `signed_out`. */
  again?: Again;
}): ReactElement {
  const words = wordsOf(provider, again ?? (signedOut ? "signed_out" : undefined));
  return (
    <div className="min-h-dvh bg-bg text-ink">
      <NotesBar />
      <main className="mx-auto box-border flex w-full max-w-md flex-col gap-ui-6 px-ui-4 pt-ui-8 pb-ui-9">
        <PageHeader.Root>
          {words.eyebrow ? (
            <PageHeader.Eyebrow>
              <Status.Root status={words.eyebrow.status}>{words.eyebrow.text}</Status.Root>
            </PageHeader.Eyebrow>
          ) : null}
          <PageHeader.Title>{words.title}</PageHeader.Title>
          <PageHeader.Lead>{words.lead}</PageHeader.Lead>
        </PageHeader.Root>
        <Button.Root
          variant="primary"
          size="lg"
          block
          nativeButton={false}
          render={<a href={signIn} />}
        >
          {words.button}
          <Button.Icon>
            <ArrowRightGlyph />
          </Button.Icon>
        </Button.Root>
        <section className="flex flex-col gap-ui-4 border-0 border-t border-solid border-rule pt-ui-6">
          <h2 className="m-0 text-nav font-(weight:--ui-weight-medium) text-muted">
            What the assistant does
          </h2>
          <WhatItDoes />
        </section>
      </main>
    </div>
  );
}
