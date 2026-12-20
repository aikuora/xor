// A system's key on its page, by where it stands: sealed, with replacing and revoking it; being
// revoked, with what is done and what is left; revoked or never entered, with entering a new one.
import { BanGlyph, Button, KeyGlyph, Panel, Steps } from "@aikuora/ui";
import { useState } from "react";
import type { ReactElement } from "react";

import { ConfirmItsYou } from "../acts/confirm.tsx";
import type { Asking } from "../acts/confirm.tsx";
import { entering } from "../approval/approved.tsx";
import { SystemKey, useEnteredWords } from "../credentials/key-card.tsx";
import { useProject } from "../project/context.ts";
import type { System } from "../project/model.ts";
import { useRevocation } from "../revocations/follow.ts";
import { RevokeKeyDialog } from "../revocations/revoke-key.tsx";

function Revoking(): ReactElement {
  return (
    <Panel.Root>
      <Panel.Header>
        <Panel.Title>Revoking</Panel.Title>
        <Panel.Meta>Usually under a minute</Panel.Meta>
      </Panel.Header>
      <Panel.Body>
        <Steps.Root direction="down">
          <Steps.Item state="done">
            <Steps.Title>New calls stopped</Steps.Title>
            <Steps.Detail>Xor refuses anything that needs this key.</Steps.Detail>
          </Steps.Item>
          <Steps.Item state="current">
            <Steps.Title>
              Deleting it from Xor’s vault, and ending the calls already on their way
            </Steps.Title>
            <Steps.Detail>A call that doesn’t end soon is marked uncertain.</Steps.Detail>
          </Steps.Item>
          <Steps.Item state="todo">
            <Steps.Title>Confirmed</Steps.Title>
          </Steps.Item>
        </Steps.Root>
      </Panel.Body>
    </Panel.Root>
  );
}

function SealedKey({ system, onEnter }: { system: System; onEnter: () => void }): ReactElement {
  const [revoking, setRevoking] = useState(false);
  const entered = useEnteredWords(system);
  return (
    <>
      <SystemKey
        system={system}
        state="sealed"
        details={`${entered} It can’t be shown: only replaced, or revoked.`}
        actions={
          <>
            <Button.Root size="sm" onClick={onEnter}>
              Replace
            </Button.Root>
            <Button.Root variant="ghost" size="sm" onClick={() => setRevoking(true)}>
              <Button.Icon>
                <BanGlyph />
              </Button.Icon>
              Revoke
            </Button.Root>
          </>
        }
      />
      <RevokeKeyDialog connector={system.name} open={revoking} onClose={() => setRevoking(false)} />
    </>
  );
}

function MissingKey({ system, onEnter }: { system: System; onEnter: () => void }): ReactElement {
  const revoked = system.keyState === "revoked";
  return (
    <SystemKey
      system={system}
      state="missing"
      details={
        revoked
          ? "Revoked. Confirmed: every call that had started ended, and nothing has left with it since."
          : `Nothing leaves for ${system.name} until a project admin enters it.`
      }
      actions={
        <Button.Root variant="primary" size="sm" onClick={onEnter}>
          <Button.Icon>
            <KeyGlyph />
          </Button.Icon>
          {revoked ? "Enter a new key" : "Enter key"}
        </Button.Root>
      }
    />
  );
}

export function KeyPanel({ system }: { system: System }): ReactElement {
  const { project } = useProject();
  const [asking, setAsking] = useState<Asking | null>(null);
  const following = system.keyState === "revoked" ? (system.key?.credential_id ?? null) : null;
  const revocation = useRevocation(project.id, following);
  const enter = () => setAsking(entering(system.name));
  const confirm = <ConfirmItsYou asking={asking} onClose={() => setAsking(null)} />;
  if (system.keyState === "revoked" && revocation !== "confirmed") {
    return (
      <>
        <SystemKey
          system={system}
          state="revoking"
          details="You asked, after signing in again. Xor no longer sends anything with it."
        />
        <Revoking />
      </>
    );
  }
  return (
    <>
      {system.keyState === "live" ? (
        <SealedKey system={system} onEnter={enter} />
      ) : (
        <MissingKey system={system} onEnter={enter} />
      )}
      {confirm}
    </>
  );
}
