// A key as an object with a state: sealed, being revoked, revoked or never entered, whether a
// system's or a model provider's. Never a character of the key itself: who entered it and when, and
// what can be done with it.
import { KeyCard } from "@aikuora/ui";
import type { KeyCardState } from "@aikuora/ui";
import type { ReactElement, ReactNode } from "react";

import type { RevocationState } from "../api/generated/platform.ts";
import { useProject } from "../project/context.ts";
import type { Keyed } from "../project/model.ts";
import { whenWords } from "../project/words.ts";

const STATUS: Record<KeyCardState, string> = {
  sealed: "Sealed",
  revoking: "Revoking",
  missing: "No key",
  revoked: "Revoked",
};

/**
 * Where a key stands on its card: sealed while live; being revoked until its revocation is read
 * as confirmed, then revoked; and missing while none was ever entered.
 */
export function cardStateOf(keyed: Keyed, revocation: RevocationState | null): KeyCardState {
  if (keyed.state === "live") return "sealed";
  if (keyed.state === "none") return "missing";
  return revocation === "confirmed" ? "revoked" : "revoking";
}

export function KeyOf({
  keyed,
  state,
  details,
  actions,
}: {
  keyed: Keyed;
  state: KeyCardState;
  details?: ReactNode;
  actions?: ReactNode;
}): ReactElement {
  return (
    <KeyCard.Root state={state}>
      <KeyCard.Header>
        <KeyCard.Name>
          {keyed.target.name} {keyed.words}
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
export function useEnteredWords(keyed: Keyed | undefined): string {
  const { project } = useProject();
  if (keyed === undefined || keyed.state !== "live") return "";
  const who =
    keyed.enteredBy === project.person.id
      ? "you"
      : keyed.enteredBy === null
        ? "the operator"
        : "another project admin";
  const when = keyed.enteredAt ? `, ${whenWords(keyed.enteredAt, project.readAt)}` : "";
  return `Entered by ${who}${when}.`;
}
