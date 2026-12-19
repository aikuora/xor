// What the platform API answered, read as console needs it: a failed answer becomes an
// `ApiFailure` with its status and the API's own words, so each screen says what went wrong.

/** An answer of the platform API that is not the one asked for. */
export class ApiFailure extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = "ApiFailure";
    this.status = status;
  }
}

/** The API's words in a failed answer, when it gave them. */
function words(data: unknown): string | null {
  if (typeof data === "object" && data !== null && "error" in data) {
    return typeof data.error === "string" ? data.error : null;
  }
  return null;
}

/** The failure an answer other than the one asked for stands for. */
export function failure(answer: { status: number; data: unknown }): ApiFailure {
  return new ApiFailure(
    answer.status,
    words(answer.data) ?? `the platform answered ${answer.status}`,
  );
}

/** The status of an answer that means the person must sign in again. */
export const SIGNED_OUT = 401;
/** The status of an answer whose session's person is not, or no longer, a project admin. */
export const NOT_ADMIN = 403;

/** What went wrong, in the words the failure carries. */
export function failureWords(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
