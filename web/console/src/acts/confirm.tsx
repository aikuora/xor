// "Confirm it's you": before an act, the person signs in again at their provider, which proves it
// is them, right now. Asking for the act and leaving for the provider happen here.
import { ArrowRightGlyph, Button, Dialog, PersonGlyph, Text, Tile } from "@aikuora/ui";
import { useRef } from "react";
import type { ReactElement } from "react";

import type { ActRequest } from "../api/generated/platform.ts";
import { useProject } from "../project/context.ts";
import { providerName } from "../project/words.ts";
import { useAsking } from "./asking.ts";

export interface Asking {
  /** What the act does, in the dialog's words: "To approve", "To revoke notes’s key". */
  purpose: string;
  request: ActRequest;
}

function Who({ provider }: { provider: string }): ReactElement {
  return (
    <div className="flex w-full items-center gap-ui-3 rounded-ui-md bg-surface-sunk px-ui-3 py-ui-2 text-left shadow-ui-well">
      <Tile.Root shape="round" size="sm">
        <PersonGlyph />
      </Tile.Root>
      <span className="flex min-w-0 flex-col">
        <span className="text-nav text-ink">You</span>
        <span className="truncate text-meta text-muted">Signed in with {provider}</span>
      </span>
    </div>
  );
}

function Choices({
  provider,
  busy,
  onGo,
  onCancel,
}: {
  provider: string;
  busy: boolean;
  onGo: () => void;
  onCancel: () => void;
}): ReactElement {
  return (
    <div className="flex w-full flex-col gap-ui-2">
      <Button.Root variant="primary" block loading={busy} onClick={onGo}>
        Continue with {provider}
        <Button.Icon>
          <ArrowRightGlyph />
        </Button.Icon>
      </Button.Root>
      <Button.Root variant="ghost" block onClick={onCancel}>
        Cancel
      </Button.Root>
    </div>
  );
}

export function ConfirmItsYou({
  asking,
  onClose,
}: {
  asking: Asking | null;
  onClose: () => void;
}): ReactElement {
  const { project } = useProject();
  const popup = useRef<HTMLDivElement>(null);
  const state = useAsking();
  const provider = providerName(project.person.issuer);
  const close = () => {
    state.reset();
    onClose();
  };
  return (
    <Dialog.Root open={asking !== null} onOpenChange={(open) => (open ? undefined : close())}>
      <Dialog.Popup
        ref={popup}
        initialFocus={popup}
        size="sm"
        className="items-center gap-ui-4 px-ui-5 pt-ui-6 pb-ui-5 text-center"
      >
        <Tile.Root size="lg">
          <span className="font-ui font-semibold">{provider.charAt(0).toUpperCase()}</span>
        </Tile.Root>
        <div className="flex flex-col gap-ui-2">
          <Dialog.Title size="lg">Confirm it’s you</Dialog.Title>
          <Dialog.Description>
            {asking?.purpose ?? ""}, sign in again with {provider}. It proves it’s you, right now,
            before anything changes.
          </Dialog.Description>
        </div>
        <Who provider={provider} />
        <Choices
          provider={provider}
          busy={state.busy}
          onGo={() => asking && state.ask(asking.request)}
          onCancel={close}
        />
        {state.failed ? (
          <Text size="meta" role="alert">
            It couldn’t start: {state.failed}
          </Text>
        ) : null}
        <p className="m-0 text-[12px] leading-snug text-subtle">
          {provider} asks for your password even if you are signed in. Act within 5 minutes of
          signing in.
        </p>
      </Dialog.Popup>
    </Dialog.Root>
  );
}
