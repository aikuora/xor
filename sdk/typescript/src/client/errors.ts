// What the session client throws when the platform does not give what was asked, so an app can
// tell a turn under way from any other refusal by type.

/** An answer of the platform other than the one asked for, with its status and its own words. */
export class PlatformError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = "PlatformError";
    this.status = status;
  }
}

/** The status the platform refuses a new message with while the session's turn is under way. */
export const TURN_UNDER_WAY = 409;

/**
 * A new message while the session's turn is under way: send it once the turn has ended, or send
 * the message of the turn again with its own id, which gets that message's answer.
 */
export class TurnUnderWay extends PlatformError {
  constructor(message: string) {
    super(TURN_UNDER_WAY, message);
    this.name = "TurnUnderWay";
  }
}

/** An answer that is not what the platform API's contract says. */
export class UnexpectedAnswer extends Error {
  constructor(message: string) {
    super(message);
    this.name = "UnexpectedAnswer";
  }
}

/** The platform's own words in a refused answer's body, when it gave them. */
function words(data: unknown, status: number): string {
  if (typeof data === "object" && data !== null && "error" in data) {
    if (typeof data.error === "string") {
      return data.error;
    }
  }
  return `the platform answered ${status}`;
}

/** The error an answer with `status` and `data` other than the one asked for stands for. */
export function refused(status: number, data: unknown): PlatformError {
  const message = words(data, status);
  return status === TURN_UNDER_WAY ? new TurnUnderWay(message) : new PlatformError(status, message);
}
