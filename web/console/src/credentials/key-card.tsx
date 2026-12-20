// A system's key as an object with a state: sealed, being revoked, revoked or never entered. Never a
// character of the key itself: who entered it and when, and what can be done with it.
import { KeyCard } from "@aikuora/ui";
import type { KeyCardState } from "@aikuora/ui";
import type { ReactElement, ReactNode } from "react";

import { useProject } from "../project/context.ts";
import type { System } from "../project/model.ts";
import { credentialWords, whenWords } from "../project/words.ts";

const STATUS: Record<KeyCardState, string> = {
  sealed: "Sealed",
  revoking: "Revoking",
  missing: "No key",
  revoked: "Revoked",
};

export function SystemKey({
  system,
  state,
  details,
  actions,
}: {
  system: System;
  state: KeyCardState;
  details?: ReactNode;
  actions?: ReactNode;
}): ReactElement {
  return (
    <KeyCard.Root state={state}>
      <KeyCard.Header>
        <KeyCard.Name>
          {system.name} {credentialWords(system.credential)}
        </KeyCard.Name>
        <KeyCard.Status>{STATUS[state]}</KeyCard.Status>
      </KeyCard.Header>
      {state === "sealed" || state === "revoking" ? <KeyCard.Masked /> : null}
      {details ? <KeyCard.Details>{details}</KeyCard.Details> : null}
      {actions ? <KeyCard.Actions>{actions}</KeyCard.Actions> : null}
    </KeyCard.Root>
  );
}

/** Who entered a live key and when, as its card says. */
export function useEnteredWords(system: System | undefined): string {
  const { project } = useProject();
  const key = system?.key ?? null;
  if (key === null || key.state !== "live") return "";
  const who =
    key.entered_by === project.person.id
      ? "you"
      : key.entered_by === null
        ? "the operator"
        : "another project admin";
  const when = key.entered_at ? `, ${whenWords(key.entered_at, project.readAt)}` : "";
  return `Entered by ${who}${when}.`;
}
