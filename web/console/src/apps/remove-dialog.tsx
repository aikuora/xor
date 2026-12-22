// Removing an app: what it stops, said before it is done, the end users it signs out first; then
// signing in again, which the act asks for, and the act is performed when the browser comes back.
import { Dialog } from "@aikuora/ui";
import type { ReactElement } from "react";

import { useProject } from "../project/context.ts";
import { providerName } from "../project/words.ts";
import { RevokeDialog, SignInAgainDecision } from "../revocations/dialog.tsx";
import type { AppAt } from "./apps.ts";

const CONSEQUENCES = [
  "Everyone signed in through it is signed out at once: their next request is refused, and their open conversations stop.",
  "Its secret stops working. Adding the app again makes a new one, and signs no one back in.",
  "A write someone already approved still goes out.",
];

export function RemoveAppDialog({
  app,
  busy,
  failed,
  onClose,
  onRemove,
}: {
  /** The app to remove; none while the dialog is closed. */
  app: AppAt | null;
  busy: boolean;
  failed: string | null;
  onClose: () => void;
  onRemove: (app: AppAt) => void;
}): ReactElement {
  const { project } = useProject();
  const description = app ? (
    <>
      <Dialog.Description>
        <span className="font-code wrap-anywhere text-ink">{app.clientId}</span> stops signing
        people in to {project.name} at {providerName(app.issuer)}, right away.
      </Dialog.Description>
      <ul className="m-0 flex list-disc flex-col gap-ui-3 pl-ui-5 text-nav leading-normal text-muted">
        {CONSEQUENCES.map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
    </>
  ) : null;
  return (
    <RevokeDialog
      open={app !== null}
      onClose={onClose}
      title="Remove this app?"
      description={description}
      failed={failed}
    >
      <SignInAgainDecision
        label="Remove app"
        busy={busy}
        onCancel={onClose}
        onConfirm={() => app && onRemove(app)}
      />
    </RevokeDialog>
  );
}
