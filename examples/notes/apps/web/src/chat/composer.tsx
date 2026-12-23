// Where the person writes to the assistant: one field and its send button, held while the
// assistant works or waits for an answer, with the reason in the field.
import { Composer as Field } from "@aikuora/ui";
import type { ReactElement } from "react";

/** Why nothing can be sent now, said in the field; none while the person may write. */
export type Held = "working" | "waiting" | null;

const PLACEHOLDER = "Ask the assistant to add a note, or to list them";

const HELD: Record<Exclude<Held, null>, string> = {
  working: "The assistant is working on its answer…",
  waiting: "Approve or reject its request above to go on",
};

export function Composer({
  draft,
  held,
  onDraft,
  onSend,
}: {
  draft: string;
  held: Held;
  onDraft: (text: string) => void;
  onSend: (text: string) => void;
}): ReactElement {
  return (
    <Field.Root
      value={draft}
      onValueChange={onDraft}
      onSend={onSend}
      held={held === null ? undefined : HELD[held]}
    >
      <Field.Input label="Message to the assistant" placeholder={PLACEHOLDER} />
      <Field.Send />
    </Field.Root>
  );
}
