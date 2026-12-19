// One thing the AI may do, or asks to do, in a system, as a person decides on it: what it would do,
// what it sends, the builder's own words shown as they wrote them, and the technical detail.
import {
  Disclosure,
  Facts,
  Flow,
  PenGlyph,
  Quote,
  SearchGlyph,
  Statement,
  TagList,
} from "@aikuora/ui";
import type { ReactElement } from "react";

import type { Action, System } from "../project/model.ts";
import { AppTile, GateTile, SystemTile } from "../project/tiles.tsx";
import { changes, credentialWords, effectWords, travelWords } from "../project/words.ts";

/** The request an endpoint makes, as a developer reads it. */
export function requestOf(action: Action, host: string | null): string {
  const { method, path } = action.endpoint;
  return host === null ? `${method} ${path}` : `${method} https://${host}${path}`;
}

export function Passage({ project, system }: { project: string; system: System }): ReactElement {
  return (
    <Flow.Root>
      <Flow.Stop>
        <AppTile />
        <Flow.Name>{project}’s AI</Flow.Name>
        <Flow.Caption>When someone asks it</Flow.Caption>
      </Flow.Stop>
      <Flow.Stop crossing="Asks">
        <GateTile />
        <Flow.Name>Xor</Flow.Name>
        <Flow.Caption>Checks it is allowed, adds the key</Flow.Caption>
      </Flow.Stop>
      <Flow.Stop crossing="Sends it">
        <SystemTile name={system.name} />
        <Flow.Name>{system.name}</Flow.Name>
        <Flow.Caption>{system.host ?? "Its address"}</Flow.Caption>
      </Flow.Stop>
    </Flow.Root>
  );
}

export function EffectStatement({
  action,
  project,
}: {
  action: Action;
  project: string;
}): ReactElement {
  if (changes(action.endpoint.effect)) {
    return (
      <Statement.Root tone="waiting">
        <Statement.Icon>
          <PenGlyph />
        </Statement.Icon>
        <Statement.Title>It changes something outside {project}.</Statement.Title>
        <Statement.Description>
          What it sends really arrives, and may not be taken back.
        </Statement.Description>
      </Statement.Root>
    );
  }
  return (
    <Statement.Root>
      <Statement.Icon>
        <SearchGlyph />
      </Statement.Icon>
      <Statement.Title>It only looks. Nothing changes outside {project}.</Statement.Title>
    </Statement.Root>
  );
}

/** What it sends: each fact by its name, and where it travels. */
export function Sends({ action }: { action: Action }): ReactElement {
  const facts = Object.entries(action.endpoint.facts);
  if (facts.length === 0) {
    return <p className="m-0 text-nav text-muted">No values of its own: only the call itself.</p>;
  }
  return (
    <TagList.Root>
      {facts.map(([name, travel]) => (
        <TagList.Item key={name}>
          <TagList.Name>{name}</TagList.Name>
          <TagList.Hint>{travelWords(travel)}</TagList.Hint>
        </TagList.Item>
      ))}
    </TagList.Root>
  );
}

/**
 * The builder's words for the tool, exactly as they wrote them: always as text, never as markup,
 * so what a builder writes can only ever be read.
 */
export function BuilderWords({ description }: { description: string | null }): ReactElement {
  return (
    <Quote.Root>
      <Quote.Text>{description ?? "No words of its own in the newest version."}</Quote.Text>
      <Quote.Source>
        Written by the project’s developers, shown exactly as they wrote it.
      </Quote.Source>
    </Quote.Root>
  );
}

export function Technical({
  action,
  system,
  version,
}: {
  action: Action;
  system: System;
  version?: string;
}): ReactElement {
  const fields = Object.keys(action.endpoint.facts);
  const rows = [
    { label: "Tool", value: action.tool },
    { label: "Endpoint", value: `${action.endpoint.connector}.${action.endpoint.name}` },
    { label: "Request", value: requestOf(action, system.host) },
    { label: "Fields", value: fields.length > 0 ? fields.join(", ") : "None" },
    {
      label: "Effect",
      value: `${action.endpoint.effect} · ${effectWords(action.endpoint.effect).toLowerCase()}`,
    },
    { label: "Key", value: `${credentialWords(system.credential)}, added by Xor` },
    ...(version ? [{ label: "Version", value: version }] : []),
  ];
  return (
    <Disclosure.Root>
      <Disclosure.Trigger hint="For developers">Technical details</Disclosure.Trigger>
      <Disclosure.Panel>
        <Facts.Root layout="table">
          {rows.map((row) => (
            <Facts.Item key={row.label}>
              <Facts.Label>{row.label}</Facts.Label>
              <Facts.Value mono>{row.value}</Facts.Value>
            </Facts.Item>
          ))}
        </Facts.Root>
      </Disclosure.Panel>
    </Disclosure.Root>
  );
}
