// Sealing the key the person typed and performing the act with it: the field's value is read once,
// sealed, and the field cleared before the platform is even asked, and again whatever it answers.
import { useNavigate } from "@tanstack/react-router";
import { useRef, useState } from "react";
import type { FormEvent, RefObject } from "react";

import { failure } from "../api/answers.ts";
import { performAct } from "../api/generated/platform.ts";
import { forgetAct } from "../acts/pending.ts";
import type { PendingAct } from "../acts/pending.ts";
import { useProject } from "../project/context.ts";
import { sealCredential } from "../sealing/seal.ts";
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
    const sealed = await sealCredential(input.value, { project: project.id, ...act });
    input.value = "";
    const answer = await performAct(project.id, act.id, { sealed });
    if (answer.status !== 200) throw failure(answer);
    forgetAct(window.sessionStorage, project.id);
    await reload();
    await navigate({
      to: "/$project/systems/$connector/sealed",
      params: { project: project.id, connector: act.connector },
    });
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
