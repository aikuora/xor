// Revoking one thing the AI may do: no new sign-in, the Grant stops applying at once, and its
// revocation is followed until the calls already on their way through it ended.
import { Button, Dialog } from "@aikuora/ui";
import { useState } from "react";
import type { ReactElement } from "react";

import { failureWords } from "../api/answers.ts";
import { useProject } from "../project/context.ts";
import type { Action } from "../project/model.ts";
import { RevokeDialog } from "./dialog.tsx";
import { revokeAction } from "./grants.ts";

export function RevokeActionDialog({
  action,
  onClose,
}: {
  action: Action | null;
  onClose: () => void;
}): ReactElement {
  const { project, reload } = useProject();
  const [state, setState] = useState<{ busy: boolean; failed: string | null }>({
    busy: false,
    failed: null,
  });
  const revoke = async (revoked: Action, grant: string) => {
    setState({ busy: true, failed: null });
    try {
      await revokeAction(
        window.sessionStorage,
        project.id,
        grant,
        revoked.tool,
        revoked.endpoint.connector,
      );
      await reload();
      setState({ busy: false, failed: null });
      onClose();
    } catch (error) {
      setState({ busy: false, failed: failureWords(error) });
    }
  };
  const endpoint = action ? `${action.endpoint.connector}.${action.endpoint.name}` : "";
  const description = (
    <Dialog.Description>
      {project.name}’s AI stops using {endpoint} through it, right away. A new version has to ask
      for it again, and a project admin approve it.
    </Dialog.Description>
  );
  return (
    <RevokeDialog
      open={action !== null}
      onClose={onClose}
      title={`Revoke ${action?.tool ?? ""}?`}
      description={description}
      failed={state.failed}
    >
      <Button.Root variant="ghost" onClick={onClose}>
        Cancel
      </Button.Root>
      <Button.Root
        variant="danger"
        loading={state.busy}
        onClick={() => (action?.grant ? void revoke(action, action.grant) : undefined)}
      >
        Revoke
      </Button.Root>
    </RevokeDialog>
  );
}
