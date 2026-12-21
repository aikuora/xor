// Entering a key, a system's or a model provider's, after signing in again for it: the key stays in
// this page's memory only, is sealed in this browser for the project's key, sent with the act, and
// the field is cleared, whatever the platform answers.
import {
  AccessList,
  Button,
  BrowserGlyph,
  Field,
  Flow,
  LockGlyph,
  SafeGlyph,
  Status,
  Text,
  Tile,
} from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import type { ReactElement } from "react";

import { ConfirmItsYou } from "../acts/confirm.tsx";
import type { Asking } from "../acts/confirm.tsx";
import { useProject } from "../project/context.ts";
import { Focus, Heading, Part, You } from "../project/focus.tsx";
import type { Back } from "../project/focus.tsx";
import { SystemTile } from "../project/tiles.tsx";
import { providerName, whoseApiWords } from "../project/words.ts";
import type { KeyTarget } from "../sealing/info.ts";
import { entering, keyPageOf, keyedOf } from "./keyed.ts";
import { useSaving } from "./save.ts";
import type { Entering, Saving } from "./save.ts";

function Sealing({ system }: { system: string }): ReactElement {
  return (
    <div className="border-0 border-t border-solid border-rule pt-ui-5">
      <Flow.Root>
        <Flow.Stop>
          <Tile.Root>
            <BrowserGlyph />
          </Tile.Root>
          <Flow.Name>This browser</Flow.Name>
          <Flow.Caption>Seals it before it leaves</Flow.Caption>
        </Flow.Stop>
        <Flow.Stop crossing="Sealed">
          <Tile.Root>
            <SafeGlyph />
          </Tile.Root>
          <Flow.Name>Xor’s vault</Flow.Name>
          <Flow.Caption>The only place that can open it</Flow.Caption>
        </Flow.Stop>
        <Flow.Stop crossing={`Opened only to call ${system}`}>
          <SystemTile name={system} />
          <Flow.Name>{system}</Flow.Name>
          <Flow.Caption>The only place it is sent</Flow.Caption>
        </Flow.Stop>
      </Flow.Root>
    </div>
  );
}

function WhoReads({ project, system }: { project: string; system: string }): ReactElement {
  const parties = [
    {
      who: "You",
      detail: "It is never shown again, not even to you",
      sees: false,
      answer: "Never",
    },
    {
      who: `${project}’s developers`,
      detail: "Not in the code, the logs or the database",
      sees: false,
      answer: "Never",
    },
    {
      who: `${project}’s AI`,
      detail: "It asks Xor to act; it never holds the key",
      sees: false,
      answer: "Never",
    },
    {
      who: "Xor’s vault",
      detail: `Opens it for each call to ${system}, then forgets it`,
      sees: true,
      answer: `Only to call ${system}`,
    },
  ];
  return (
    <AccessList.Root>
      {parties.map((party) => (
        <AccessList.Item key={party.who} sees={party.sees}>
          <AccessList.Who>{party.who}</AccessList.Who>
          <AccessList.Detail>{party.detail}</AccessList.Detail>
          <AccessList.Answer>{party.answer}</AccessList.Answer>
        </AccessList.Item>
      ))}
    </AccessList.Root>
  );
}

const FORM = "key-entry";

function KeyForm({
  act,
  words,
  saving,
}: {
  act: Entering;
  words: string;
  saving: Saving;
}): ReactElement {
  return (
    <form
      id={FORM}
      onSubmit={saving.submit}
      className="flex flex-col gap-ui-5 rounded-ui-lg bg-surface-1 px-ui-4 py-ui-5 shadow-ui-1 sm:px-ui-5"
    >
      <Field.Root invalid={saving.failed !== null}>
        <Field.Label>
          {act.target.name} {words}
        </Field.Label>
        <Field.Control
          ref={saving.field}
          size="lg"
          type="password"
          autoComplete="off"
          spellCheck={false}
          required
          className="font-code tracking-widest"
        />
        <Field.Description>
          It is sealed the moment you save it. Nothing in this browser keeps it.
        </Field.Description>
      </Field.Root>
      {saving.failed ? (
        <Text size="nav" role="alert">
          {saving.failed}
        </Text>
      ) : null}
      <Sealing system={act.target.name} />
    </form>
  );
}

function Decision({
  cancel,
  saving,
  onAgain,
}: {
  cancel: Back;
  saving: Saving;
  onAgain: () => void;
}): ReactElement {
  return (
    <>
      <Button.Root
        variant="ghost"
        nativeButton={false}
        render={<Link to={cancel.to} params={cancel.params} />}
      >
        Cancel
      </Button.Root>
      {saving.again ? (
        <Button.Root variant="primary" onClick={onAgain}>
          Sign in again
        </Button.Root>
      ) : (
        <Button.Root variant="primary" type="submit" form={FORM} loading={saving.busy}>
          <Button.Icon>
            <LockGlyph />
          </Button.Icon>
          Seal and save
        </Button.Root>
      )}
    </>
  );
}

/** Why the key is asked for, and how to make one. */
function leadOf(project: string, target: KeyTarget): string {
  const why =
    target.purpose === "connector"
      ? `So ${project}’s AI can reach ${target.name}.`
      : `So ${project}’s AI can get its answers from ${target.name}, through ${whoseApiWords(target.kind)}.`;
  return `${why} Create one just for ${project}, so you can revoke it without touching anything else.`;
}

export function KeyEntryPage({ act }: { act: Entering }): ReactElement {
  const governed = useProject();
  const { project } = governed;
  const saving = useSaving(act);
  const [asking, setAsking] = useState<Asking | null>(null);
  const words = keyedOf(governed, act.target)?.words ?? "Key";
  const provider = providerName(project.person.issuer);
  const { name } = act.target;
  const cancel = { label: "Cancel", ...keyPageOf(project.id, act.target) };
  return (
    <Focus
      context={<span>{`${project.name} · ${name}’s key`}</span>}
      back={cancel}
      end={<You provider={provider} />}
      note={
        <>
          <LockGlyph />
          Sealed here, in this browser, before it is sent.
        </>
      }
      decision={
        <Decision cancel={cancel} saving={saving} onAgain={() => setAsking(entering(act.target))} />
      }
    >
      <Heading
        eyebrow={<Status.Root status="success">Signed in again with {provider}</Status.Root>}
        lead={leadOf(project.name, act.target)}
      >
        Enter {name}’s {words}
      </Heading>
      <KeyForm act={act} words={words} saving={saving} />
      <Part label="Who can read it once you save it">
        <WhoReads project={project.name} system={name} />
      </Part>
      <ConfirmItsYou asking={asking} onClose={() => setAsking(null)} />
    </Focus>
  );
}
