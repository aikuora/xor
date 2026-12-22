// A key on its page, a system's or a model provider's, by where it stands: sealed, with replacing
// and revoking it; being revoked, with what is done and what is left; revoked or never entered,
// with entering a new one.
import { BanGlyph, Button, KeyGlyph, Panel, Steps } from "@aikuora/ui";
import { useState } from "react";
import type { ReactElement } from "react";

import { ConfirmItsYou } from "../acts/confirm.tsx";
import type { Asking } from "../acts/confirm.tsx";
import { KeyOf, cardStateOf, useEnteredWords } from "../credentials/key-card.tsx";
import { entering } from "../credentials/keyed.ts";
import { useProject } from "../project/context.ts";
import type { Keyed } from "../project/model.ts";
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

function SealedKey({ keyed, onEnter }: { keyed: Keyed; onEnter: () => void }): ReactElement {
  const [revoking, setRevoking] = useState(false);
  const entered = useEnteredWords(keyed);
  return (
    <>
      <KeyOf
        keyed={keyed}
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
      <RevokeKeyDialog target={keyed.target} open={revoking} onClose={() => setRevoking(false)} />
    </>
  );
}

function MissingKey({ keyed, onEnter }: { keyed: Keyed; onEnter: () => void }): ReactElement {
  const revoked = keyed.state === "revoked";
  return (
    <KeyOf
      keyed={keyed}
      state={revoked ? "revoked" : "missing"}
      details={
        revoked
          ? "Revoked. Confirmed: every call that had started ended, and nothing has left with it since."
          : `Nothing leaves for ${keyed.target.name} until a project admin enters it.`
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

export function KeyPanel({ keyed }: { keyed: Keyed }): ReactElement {
  const { project } = useProject();
  const [asking, setAsking] = useState<Asking | null>(null);
  const following = keyed.state === "revoked" ? keyed.id : null;
  const revocation = useRevocation(project.id, following);
  const enter = () => setAsking(entering(keyed.target));
  const confirm = <ConfirmItsYou asking={asking} onClose={() => setAsking(null)} />;
  const state = cardStateOf(keyed, revocation);
  if (state === "revoking") {
    return (
      <>
        <KeyOf
          keyed={keyed}
          state="revoking"
          details="You asked, after signing in again. Xor no longer sends anything with it."
        />
        <Revoking />
      </>
    );
  }
  return (
    <>
      {state === "sealed" ? (
        <SealedKey keyed={keyed} onEnter={enter} />
      ) : (
        <MissingKey keyed={keyed} onEnter={enter} />
      )}
      {confirm}
    </>
  );
}
