// Sealing the key the person typed and performing the act with it: the field's value is read once,
// sealed, and the field cleared before the platform is even asked, and again whatever it answers.
// The platform receives the sealed key and nothing else.
import { useNavigate } from "@tanstack/react-router";
import { useRef, useState } from "react";
import type { FormEvent, RefObject } from "react";

import { failure } from "../api/answers.ts";
import { performAct } from "../api/generated/platform.ts";
import { forgetAct } from "../acts/pending.ts";
import type { PendingAct } from "../acts/pending.ts";
import { useProject } from "../project/context.ts";
import { sealCredential } from "../sealing/seal.ts";
import { sealedPageOf } from "./keyed.ts";
import { performedWords } from "./performed.ts";

export type Entering = Extract<PendingAct, { kind: "enter_credential" }>;

export interface Saving {
  field: RefObject<HTMLInputElement | null>;
  busy: boolean;
  failed: string | null;
  /** Whether only signing in again lets the person try once more. */
  again: boolean;
  submit: (event: FormEvent<HTMLFormElement>) => void;
}

/**
 * Seals what `input` holds for `act`'s key, clears it, and performs the act in `project` with the
 * sealed key as its whole payload; throws what the platform refused.
 */
export async function sealAndPerform(
  input: Pick<HTMLInputElement, "value">,
  project: string,
  act: Entering,
): Promise<void> {
  const { target, key, publicKey, ticket } = act;
  const sealed = await sealCredential(input.value, { project, target, key, publicKey, ticket });
  input.value = "";
  const answer = await performAct(project, act.id, { sealed });
  if (answer.status !== 200) throw failure(answer);
}

export function useSaving(act: Entering): Saving {
  const { project, reload } = useProject();
  const navigate = useNavigate();
  const field = useRef<HTMLInputElement>(null);
  const [state, setState] = useState<Omit<Saving, "field" | "submit">>({
    busy: false,
    failed: null,
    again: false,
  });
  const save = async (input: HTMLInputElement) => {
    await sealAndPerform(input, project.id, act);
    forgetAct(window.sessionStorage, project.id);
    await reload();
    await navigate(sealedPageOf(project.id, act.target));
  };
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const input = field.current;
    if (input === null || input.value.length === 0) return;
    setState({ busy: true, failed: null, again: false });
    save(input)
      .catch((error: unknown) => setState({ busy: false, ...performedWords(error) }))
      .finally(() => {
        input.value = "";
      });
  };
  return { field, ...state, submit };
}
