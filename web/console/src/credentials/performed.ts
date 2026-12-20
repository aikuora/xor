// What a refused act means for the person, by the platform's answer: whether signing in again
// would let them do it.
import { ApiFailure } from "../api/answers.ts";

const FORBIDDEN = 403;
const CONFLICT = 409;

export function performedWords(error: unknown): { failed: string; again: boolean } {
  if (error instanceof ApiFailure && error.status === FORBIDDEN) {
    return {
      failed: "More than 5 minutes passed since you signed in again. Sign in again to do it.",
      again: true,
    };
  }
  if (error instanceof ApiFailure && error.status === CONFLICT) {
    return {
      failed:
        "It was already done, or what it was about changed since. Sign in again to do it anew.",
      again: true,
    };
  }
  return {
    failed: `It couldn’t be done: ${error instanceof Error ? error.message : String(error)}`,
    again: false,
  };
}
