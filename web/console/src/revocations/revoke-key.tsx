// Revoking a system's key: what it stops, said before it is done; then signing in again, which the
// act asks for, and the act is performed when the browser comes back.
import { ArrowRightGlyph, Button, Dialog, ShieldCheckGlyph } from "@aikuora/ui";
import type { ReactElement } from "react";

import { useAsking } from "../acts/asking.ts";
import { useProject } from "../project/context.ts";
import { RevokeDialog } from "./dialog.tsx";

export function RevokeKeyDialog({
  connector,
  open,
  onClose,
}: {
  connector: string;
  open: boolean;
  onClose: () => void;
}): ReactElement {
  const { project } = useProject();
  const state = useAsking();
  const consequences = [
    "Nothing new leaves with it, not even what someone approved a moment ago.",
    `Xor deletes it from its vault. To restore ${connector}, someone enters a new key.`,
    "It’s confirmed once the calls already on their way have ended.",
  ];
  const description = (
    <>
      <Dialog.Description>
        {project.name}’s AI stops reaching {connector}, for everyone, right away.
      </Dialog.Description>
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
      title={`Revoke ${connector}’s key?`}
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
        onClick={() => state.ask({ kind: "revoke_credential", connector })}
      >
        Revoke key
        <Button.Icon>
          <ArrowRightGlyph />
        </Button.Icon>
      </Button.Root>
    </RevokeDialog>
  );
}
