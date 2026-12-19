// A focused moment, away from the sections: signing in, reviewing a version, entering a key. One
// column with a way back, what it is about, and its decision at the foot.
import { FocusLayout } from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement, ReactNode } from "react";

import { XorMark } from "./xor-mark.tsx";

export interface Back {
  label: string;
  to: string;
  params?: Record<string, string>;
}

export function Focus({
  context,
  back,
  end,
  decision,
  note,
  narrow = false,
  children,
}: {
  context: ReactNode;
  back?: Back;
  end?: ReactNode;
  decision?: ReactNode;
  note?: ReactNode;
  /** A short moment, read in one narrower column: signing in, or a refusal. */
  narrow?: boolean;
  children: ReactNode;
}): ReactElement {
  return (
    <FocusLayout.Root>
      <FocusLayout.Header>
        {back ? (
          <FocusLayout.Back render={<Link to={back.to} params={back.params} />}>
            {back.label}
          </FocusLayout.Back>
        ) : null}
        <FocusLayout.Context>
          <XorMark className="size-5" />
          {context}
        </FocusLayout.Context>
        {end ? <FocusLayout.End>{end}</FocusLayout.End> : null}
      </FocusLayout.Header>
      <FocusLayout.Body className={narrow ? "max-w-[560px]" : undefined}>
        {children}
      </FocusLayout.Body>
      {decision ? (
        <FocusLayout.Footer>
          {note ? <FocusLayout.Note>{note}</FocusLayout.Note> : null}
          <FocusLayout.Actions>{decision}</FocusLayout.Actions>
        </FocusLayout.Footer>
      ) : null}
    </FocusLayout.Root>
  );
}

export function Heading({
  eyebrow,
  lead,
  children,
}: {
  eyebrow?: ReactNode;
  lead?: ReactNode;
  children: ReactNode;
}): ReactElement {
  return (
    <FocusLayout.Heading>
      {eyebrow ? <FocusLayout.Eyebrow>{eyebrow}</FocusLayout.Eyebrow> : null}
      <FocusLayout.Title>{children}</FocusLayout.Title>
      {lead ? <FocusLayout.Lead>{lead}</FocusLayout.Lead> : null}
    </FocusLayout.Heading>
  );
}

export function Part({ label, children }: { label: string; children: ReactNode }): ReactElement {
  return (
    <FocusLayout.Section>
      <FocusLayout.SectionTitle>{label}</FocusLayout.SectionTitle>
      {children}
    </FocusLayout.Section>
  );
}

/** The person, at the end of a focused moment's header. */
export function You({ provider }: { provider: string }): ReactElement {
  return <span className="text-meta text-muted max-sm:hidden">You · {provider}</span>;
}
