// Revoking a key, a system's or a model provider's: what it stops, said before it is done; then
// signing in again, which the act asks for, and the act is performed when the browser comes back.
import { ArrowRightGlyph, Button, Dialog, ShieldCheckGlyph } from "@aikuora/ui";
import type { ReactElement } from "react";

import { keyActRequest } from "../acts/ask.ts";
import { useAsking } from "../acts/asking.ts";
import { useProject } from "../project/context.ts";
import type { KeyTarget } from "../sealing/info.ts";
import { RevokeDialog } from "./dialog.tsx";

/** What revoking `target`'s key stops, and how it is restored, in a sentence each. */
function stopWords(project: string, target: KeyTarget): { stops: string; restore: string } {
  const { name } = target;
  return target.purpose === "connector"
    ? { stops: `${project}’s AI stops reaching ${name}`, restore: `To restore ${name}` }
    : {
        stops: `${project}’s AI stops getting answers from ${name}`,
        restore: `For ${name} to answer again`,
      };
}

export function RevokeKeyDialog({
  target,
  open,
  onClose,
}: {
  target: KeyTarget;
  open: boolean;
  onClose: () => void;
}): ReactElement {
  const { project } = useProject();
  const state = useAsking();
  const words = stopWords(project.name, target);
  const consequences = [
    "Nothing new leaves with it, not even what someone approved a moment ago.",
    `Xor deletes it from its vault. ${words.restore}, someone enters a new key.`,
    "It’s confirmed once the calls already on their way have ended.",
  ];
  const description = (
    <>
      <Dialog.Description>{words.stops}, for everyone, right away.</Dialog.Description>
      <ul className="m-0 flex list-disc flex-col gap-ui-3 pl-ui-5 text-nav leading-normal text-muted">
        {consequences.map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
    </>
  );
  return (
    <RevokeDialog
      open={open}
      onClose={onClose}
      title={`Revoke ${target.name}’s key?`}
      description={description}
      failed={state.failed}
    >
      <span className="mr-auto flex items-center gap-ui-2 text-meta text-muted">
        <ShieldCheckGlyph />
        You’ll sign in again first.
      </span>
      <Button.Root variant="ghost" onClick={onClose}>
        Cancel
      </Button.Root>
      <Button.Root
        variant="danger"
        loading={state.busy}
        onClick={() => state.ask(keyActRequest("revoke_credential", target))}
      >
        Revoke key
        <Button.Icon>
          <ArrowRightGlyph />
        </Button.Icon>
      </Button.Root>
    </RevokeDialog>
  );
}
