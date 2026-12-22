// What the client throws when the platform does not give what was asked, so an app can tell a
// turn under way, or a refused token exchange, from any other refusal by type.

import { TokenErrorError } from "../generated/platform.ts";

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

/** The status the platform refuses an answer with once its approval cannot take it. */
export const NOT_ANSWERABLE = 409;

/**
 * An answer to an approval the platform did not take: the approval was answered, expired or was
 * cancelled, the version named is not its tree's, or the node is no action of it. Reading the
 * approval again says where it stands.
 */
export class AnswerRefused extends PlatformError {
  constructor(data: unknown) {
    super(NOT_ANSWERABLE, words(data, NOT_ANSWERABLE));
    this.name = "AnswerRefused";
  }
}

/** What the token exchange and its revocation refuse with, in RFC 6749's words (section 5.2). */
export type TokenError = TokenErrorError;

/**
 * The token exchange or its revocation refused: `invalid_client`, with 401, when the app's id and
 * secret are not those of an app the project lists; `temporarily_unavailable`, with 502, when the
 * platform could not reach the provider's keys, so trading again later may work; otherwise, with
 * 400, `invalid_request`, `unsupported_grant_type` or `invalid_grant`, which never says why a token
 * was refused.
 */
export class TokenRefused extends PlatformError {
  readonly error: TokenError;

  constructor(status: number, error: TokenError) {
    super(status, error);
    this.name = "TokenRefused";
    this.error = error;
  }
}

// Read when a refusal comes, not when this module loads: the generated requests import this module
// through `fetch.ts`, so the generated codes are not there yet when it loads.
function isTokenError(value: unknown): value is TokenError {
  return typeof value === "string" && Object.values<string>(TokenErrorError).includes(value);
}

/** The error a token route's answer with `status` and `data` other than the one asked for is. */
export function tokenRefused(status: number, data: unknown): PlatformError {
  if (typeof data === "object" && data !== null && "error" in data && isTokenError(data.error)) {
    return new TokenRefused(status, data.error);
  }
  return refused(status, data);
}
