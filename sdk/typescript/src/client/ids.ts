// The ids that name the platform API's paths: a project's, a session's and a message's, each a UUID,
// checked before anything is sent so no other text ever reaches a path.

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** Whether `text` is a UUID. */
export function isUuid(text: string): boolean {
  return UUID.test(text);
}

/** `text`, checked to be a UUID, so it can name a path of the platform API. */
export function uuid(text: string, what: string): string {
  if (!isUuid(text)) {
    throw new TypeError(`${what} must be a UUID, not \`${text}\``);
  }
  return text.toLowerCase();
}
