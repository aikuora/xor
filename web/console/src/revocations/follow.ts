// Following a revocation until it is confirmed: the platform says `pending` until what it revoked
// can no longer be used and every call already on its way through it ended.
import { useEffect, useState } from "react";

import { failure } from "../api/answers.ts";
import { readRevocation } from "../api/generated/platform.ts";
import type { RevocationState } from "../api/generated/platform.ts";

/** How often a pending revocation is read again. */
export const FOLLOW_MS = 2000;

export async function revocationState(project: string, id: string): Promise<RevocationState> {
  const answer = await readRevocation(project, id);
  if (answer.status !== 200) throw failure(answer);
  return answer.data.state;
}

/** Where revocation `id` stands, read again while pending; `null` until first read or with no id. */
export function useRevocation(project: string, id: string | null): RevocationState | null {
  const [state, setState] = useState<{ id: string | null; state: RevocationState | null }>({
    id: null,
    state: null,
  });
  useEffect(() => {
    if (id === null) return undefined;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let current = true;
    const read = () => {
      revocationState(project, id).then(
        (read) => {
          if (!current) return;
          setState({ id, state: read });
          if (read === "pending") timer = setTimeout(readAgain, FOLLOW_MS);
        },
        () => {
          if (current) timer = setTimeout(readAgain, FOLLOW_MS);
        },
      );
    };
    const readAgain = () => read();
    read();
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [project, id]);
  return state.id === id ? state.state : null;
}
