// The frame of a dialog that revokes: its mark, its question, what it stops, and its decision.
import { BanGlyph, Dialog, Text } from "@aikuora/ui";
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
