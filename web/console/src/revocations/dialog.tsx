// The frame of a dialog that revokes: its mark, its question, what it stops, and its decision,
// which for an act says the person signs in again first.
import { ArrowRightGlyph, BanGlyph, Button, Dialog, ShieldCheckGlyph, Text } from "@aikuora/ui";
import { useRef } from "react";
import type { ReactElement, ReactNode } from "react";

export function RevokeDialog({
  open,
  onClose,
  title,
  description,
  failed,
  children,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  description: ReactNode;
  failed: string | null;
  children: ReactNode;
}): ReactElement {
  const popup = useRef<HTMLDivElement>(null);
  return (
    <Dialog.Root open={open} onOpenChange={(next) => (next ? undefined : onClose())}>
      <Dialog.Popup ref={popup} initialFocus={popup} className="gap-ui-4">
        <div className="flex items-center gap-ui-3">
          <span className="grid size-10 place-items-center rounded-ui-pill bg-surface-3 text-status-bad-ink">
            <BanGlyph />
          </span>
          <Dialog.Title size="lg">{title}</Dialog.Title>
        </div>
        {description}
        {failed ? (
          <Text size="meta" role="alert">
            It couldn’t be done: {failed}
          </Text>
        ) : null}
        <Dialog.Footer className="items-center">{children}</Dialog.Footer>
      </Dialog.Popup>
    </Dialog.Root>
  );
}

/** Cancelling, or going on to sign in again for the act, which then revokes. */
export function SignInAgainDecision({
  label,
  busy,
  onCancel,
  onConfirm,
}: {
  label: string;
  busy: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}): ReactElement {
  return (
    <>
      <span className="mr-auto flex items-center gap-ui-2 text-meta text-muted">
        <ShieldCheckGlyph />
        You’ll sign in again first.
      </span>
      <Button.Root variant="ghost" onClick={onCancel}>
        Cancel
      </Button.Root>
      <Button.Root variant="danger" loading={busy} onClick={onConfirm}>
        {label}
        <Button.Icon>
          <ArrowRightGlyph />
        </Button.Icon>
      </Button.Root>
    </>
  );
}
