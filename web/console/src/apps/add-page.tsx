// Adding an app at a provider the project trusts: its client id there, checked in the page before
// the platform is asked, what adding it does, and then signing in again, which the act asks for;
// once back, the platform's refusal of it, when it refused it.
import {
  BanGlyph,
  Button,
  Field,
  KeyGlyph,
  PersonGlyph,
  ShieldCheckGlyph,
  Statement,
} from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import type { FormEvent, ReactElement } from "react";

import { useProject } from "../project/context.ts";
import { Focus, Heading, Part, You } from "../project/focus.tsx";
import type { Back } from "../project/focus.tsx";
import { SystemTile } from "../project/tiles.tsx";
import { providerName } from "../project/words.ts";
import { addRefusal, refusalWords } from "./apps.ts";
import type { Refusal, TrustedIssuer } from "./apps.ts";

const FORM = "app-entry";
const FIELD = "client_id";

function WhatItDoes({ project }: { project: string }): ReactElement {
  return (
    <div className="flex flex-col gap-ui-4">
      <Statement.Root>
        <Statement.Icon>
          <PersonGlyph />
        </Statement.Icon>
        <Statement.Title>Whoever signs in to it can talk to {project}’s AI.</Statement.Title>
        <Statement.Description>
          The AI acts for each of them as themselves: each sees only their own conversations, and
          approves their own writes.
        </Statement.Description>
      </Statement.Root>
      <Statement.Root>
        <Statement.Icon>
          <KeyGlyph />
        </Statement.Icon>
        <Statement.Title>Xor makes the app a secret, and shows it to you once.</Statement.Title>
        <Statement.Description>
          The app’s server sends it with every sign-in it trades, so a sign-in copied without it
          gets nothing.
        </Statement.Description>
      </Statement.Root>
      <Statement.Root>
        <Statement.Icon>
          <BanGlyph />
        </Statement.Icon>
        <Statement.Title>Removing it signs all its users out at once.</Statement.Title>
      </Statement.Root>
    </div>
  );
}

function ClientIdForm({
  trusted,
  clientId,
  refusal,
  onContinue,
}: {
  trusted: TrustedIssuer;
  clientId: string;
  refusal: Refusal | null;
  onContinue: (clientId: string) => void;
}): ReactElement {
  const [checked, setChecked] = useState<Refusal | null>(null);
  const [typed, setTyped] = useState(clientId);
  const { issuer } = trusted;
  const provider = providerName(issuer);
  // The platform's refusal holds only for the client id it refused.
  const shown = checked ?? (typed === clientId ? refusal : null);
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const refused = addRefusal(typed, trusted);
    setChecked(refused);
    if (refused === null) onContinue(typed);
  };
  return (
    <form
      id={FORM}
      onSubmit={submit}
      noValidate
      className="flex flex-col gap-ui-5 rounded-ui-lg bg-surface-1 px-ui-4 py-ui-5 shadow-ui-1 sm:px-ui-5"
    >
      <Field.Root invalid={shown !== null}>
        <Field.Label>The app’s client id at {provider}</Field.Label>
        <Field.Control
          name={FIELD}
          size="lg"
          value={typed}
          onChange={(event) => {
            setTyped(event.currentTarget.value);
            setChecked(null);
          }}
          autoComplete="off"
          spellCheck={false}
          className="font-code"
        />
        <Field.Description>
          As the app is registered at {provider}. It names the app; it isn’t a secret.
        </Field.Description>
        {shown ? <Field.Error>{refusalWords(shown, typed, issuer)}</Field.Error> : null}
      </Field.Root>
    </form>
  );
}

function Decision({ back }: { back: Back }): ReactElement {
  return (
    <>
      <Button.Root
        variant="ghost"
        nativeButton={false}
        render={<Link to={back.to} params={back.params} />}
      >
        Cancel
      </Button.Root>
      <Button.Root variant="primary" type="submit" form={FORM}>
        Continue
      </Button.Root>
    </>
  );
}

export function AddAppPage({
  trusted,
  clientId = "",
  refusal,
  back,
  onContinue,
}: {
  trusted: TrustedIssuer;
  /** What was typed, kept when the platform refused it. */
  clientId?: string;
  /** Why the platform refused `clientId`, if it did. */
  refusal: Refusal | null;
  back: Back;
  onContinue: (clientId: string) => void;
}): ReactElement {
  const { project } = useProject();
  const { issuer } = trusted;
  const provider = providerName(issuer);
  const admin = providerName(project.person.issuer);
  return (
    <Focus
      context={<span>{project.name} · Add an app</span>}
      back={{ ...back, label: "Cancel" }}
      end={<You provider={admin} />}
      note={
        <>
          <ShieldCheckGlyph />
          You’ll sign in again with {admin} to confirm it’s you.
        </>
      }
      decision={<Decision back={back} />}
    >
      <Heading
        eyebrow={
          <>
            <SystemTile name={provider} size="xs" />
            <span className="font-code wrap-anywhere">{issuer}</span>
          </>
        }
        lead={`Its users sign in to it at ${provider}, then talk to ${project.name}’s AI as themselves.`}
      >
        Add an app at {provider}
      </Heading>
      <ClientIdForm
        trusted={trusted}
        clientId={clientId}
        refusal={refusal}
        onContinue={onContinue}
      />
      <Part label="What adding it does">
        <WhatItDoes project={project.name} />
      </Part>
    </Focus>
  );
}
