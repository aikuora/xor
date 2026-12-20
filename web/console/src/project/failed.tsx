// What a page shows when the platform can't be read: its own words, and a way to try again.
import { Button, Status } from "@aikuora/ui";
import type { ErrorComponentProps } from "@tanstack/react-router";
import type { ReactElement } from "react";

import { Focus, Heading } from "./focus.tsx";

export function Failed({ error, reset }: ErrorComponentProps): ReactElement {
  return (
    <Focus context={<span>Xor console</span>}>
      <Status.Mark status="failure" size="xl" />
      <Heading lead={error instanceof Error ? error.message : String(error)}>
        The console can’t read this project now
      </Heading>
      <div>
        <Button.Root onClick={reset}>Try again</Button.Root>
      </div>
    </Focus>
  );
}
