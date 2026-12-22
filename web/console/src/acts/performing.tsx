// The page an act is performed on once the browser is back from signing in again: what is being
// done while the platform answers, and, when it refused, why, with the way back to try again.
import { Button, SpinnerGlyph, Status } from "@aikuora/ui";
import { Link } from "@tanstack/react-router";
import type { ReactElement } from "react";

import type { Address } from "../credentials/keyed.ts";
import { useProject } from "../project/context.ts";
import { Focus, Heading } from "../project/focus.tsx";

export function PerformingPage({
  doing,
  failed,
  back,
}: {
  /** What is being done, as the heading says it while the platform answers: "Approving". */
  doing: string;
  /** Why it wasn't done, once the platform refused it. */
  failed: string | null;
  /** Where the act was asked for, to ask for it again. */
  back: Address;
}): ReactElement {
  const { project } = useProject();
  return (
    <Focus context={<span>{project.name}</span>} back={{ label: "Back", ...back }}>
      {failed === null ? (
        <>
          <SpinnerGlyph className="size-ui-6 animate-spin text-muted" />
          <Heading>{doing}…</Heading>
        </>
      ) : (
        <>
          <Status.Mark status="failure" size="xl" />
          <Heading lead={failed}>It wasn’t done</Heading>
          <div className="flex flex-wrap gap-ui-2">
            <Button.Root nativeButton={false} render={<Link {...back} />}>
              Back, to try again
            </Button.Root>
          </div>
        </>
      )}
    </Focus>
  );
}
