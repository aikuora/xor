// The actions revoked from this tab, each followed until its revocation is confirmed.
import { CheckGlyph, Notice, SpinnerGlyph } from "@aikuora/ui";
import { useEffect } from "react";
import type { ReactElement } from "react";

import { useProject } from "../project/context.ts";
import { useRevocation } from "./follow.ts";
import { forgetRevoked, revokedGrants } from "./grants.ts";
import type { RevokedGrant } from "./grants.ts";

function Following({ revoked }: { revoked: RevokedGrant }): ReactElement {
  const { project } = useProject();
  const state = useRevocation(project.id, revoked.revocation);
  useEffect(() => {
    if (state === "confirmed") forgetRevoked(window.sessionStorage, project.id, revoked.revocation);
  }, [state, project.id, revoked.revocation]);
  const confirmed = state === "confirmed";
  return (
    <Notice.Root status={confirmed ? "success" : "waiting"} role="status">
      <Notice.Icon>{confirmed ? <CheckGlyph /> : <SpinnerGlyph />}</Notice.Icon>
      {confirmed
        ? `${revoked.tool} is revoked. Confirmed: every call through it ended.`
        : `Revoking ${revoked.tool}. Nothing new goes through it; waiting for the calls already on their way.`}
    </Notice.Root>
  );
}

export function RevokedActions({ connector }: { connector: string }): ReactElement | null {
  const { project } = useProject();
  const shown = revokedGrants(window.sessionStorage, project.id).filter(
    (each) =>
      each.connector === connector &&
      !project.grants.some((grant) => grant.tool === each.tool && grant.connector === connector),
  );
  if (shown.length === 0) return null;
  return (
    <div className="flex flex-col gap-ui-2">
      {shown.map((each) => (
        <Following key={each.revocation} revoked={each} />
      ))}
    </div>
  );
}
