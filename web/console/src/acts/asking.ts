// The state of asking for an act from a dialog: busy while the platform answers, and its words
// when it refused, until the browser leaves for the provider.
import { useState } from "react";

import { failureWords } from "../api/answers.ts";
import type { ActRequest } from "../api/generated/platform.ts";
import { useProject } from "../project/context.ts";
import { askAndSignIn, browserLeaving } from "./ask.ts";

export interface AskingState {
  busy: boolean;
  failed: string | null;
  ask: (request: ActRequest) => void;
  reset: () => void;
}

export function useAsking(): AskingState {
  const { project } = useProject();
  const [state, setState] = useState<{ busy: boolean; failed: string | null }>({
    busy: false,
    failed: null,
  });
  const ask = (request: ActRequest) => {
    setState({ busy: true, failed: null });
    const version = project.waiting?.version ?? 0;
    askAndSignIn(project.id, request, version, browserLeaving()).catch((error: unknown) =>
      setState({ busy: false, failed: failureWords(error) }),
    );
  };
  return { ...state, ask, reset: () => setState({ busy: false, failed: null }) };
}
