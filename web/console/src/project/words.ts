// The console's own words for what the platform answers in its terms: a provider by its name, an
// endpoint's effect, where a fact travels, a credential's kind, a model provider's kind, a moment,
// a list.

/** Providers whose issuers a person recognizes by name. */
const KNOWN_PROVIDERS: Record<string, string> = {
  "accounts.google.com": "Google",
  "login.microsoftonline.com": "Microsoft",
  "appleid.apple.com": "Apple",
  "gitlab.com": "GitLab",
};

/** How a provider is named on a button: by name when known, else by its address's host. */
export function providerName(issuer: string): string {
  let host: string;
  try {
    host = new URL(issuer).host;
  } catch {
    return issuer;
  }
  return KNOWN_PROVIDERS[host] ?? host;
}

/** "Sign in with Google", or "Sign in at login.acme.example" for a provider known by its host. */
export function signInWith(issuer: string): string {
  const name = providerName(issuer);
  return name.includes(".") || name.includes(":") ? `Sign in at ${name}` : `Sign in with ${name}`;
}

/** Whether an endpoint changes something outside, as the project format names its effect. */
export const changes = (effect: string): boolean => effect !== "read";

export function effectWords(effect: string): string {
  return changes(effect) ? "Changes something" : "Only looks";
}

const TRAVEL: Record<string, string> = {
  path: "In the address it calls",
  query: "In the address’s query",
  body: "In what it sends",
};

export function travelWords(travel: string): string {
  return TRAVEL[travel] ?? travel;
}

const CREDENTIALS: Record<string, string> = { bearer: "API token" };

/** A credential's kind as a person names it: "API token". */
export function credentialWords(kind: string | null): string {
  return kind === null ? "Key" : (CREDENTIALS[kind] ?? kind);
}

/** What a model provider's key is called, whatever its kind. */
export const MODEL_KEY_WORDS = "API key";

const MODEL_KINDS: Record<string, { name: string; api: string }> = {
  anthropic: { name: "Anthropic", api: "Messages API" },
  openai: { name: "OpenAI", api: "Responses API" },
};

/** A model provider's kind as a person names it: "Anthropic". */
export function kindWords(kind: string): string {
  return MODEL_KINDS[kind]?.name ?? kind;
}

/** The API a model provider's kind speaks: "Messages API". */
export function apiWords(kind: string): string {
  return MODEL_KINDS[kind]?.api ?? kind;
}

/** The API a model provider's kind speaks, with whose it is: "Anthropic’s Messages API". */
export function whoseApiWords(kind: string): string {
  return `${kindWords(kind)}’s ${apiWords(kind)}`;
}

/** "a", "a and b", "a, b and c". */
export function listWords(items: readonly string[]): string {
  if (items.length < 2) return items[0] ?? "";
  return `${items.slice(0, -1).join(", ")} and ${items.at(-1)}`;
}

/** A count with its noun: "1 change", "3 changes". */
export function counted(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

const sameDay = (a: Date, b: Date, timeZone?: string): boolean => {
  const day = new Intl.DateTimeFormat("en-CA", { timeZone, dateStyle: "short" });
  return day.format(a) === day.format(b);
};

/** A moment as a person reads it: "today at 09:46", "Dec 10 at 16:04". */
export function whenWords(iso: string, now: Date, timeZone?: string): string {
  const at = new Date(iso);
  const time = new Intl.DateTimeFormat("en-GB", {
    timeZone,
    hour: "2-digit",
    minute: "2-digit",
  }).format(at);
  if (sameDay(at, now, timeZone)) return `today at ${time}`;
  const day = new Intl.DateTimeFormat("en-US", { timeZone, month: "short", day: "numeric" }).format(
    at,
  );
  return `${day} at ${time}`;
}

/** Today, as a page's eyebrow says it: "Thursday, December 18". */
export function todayWords(now: Date, timeZone?: string): string {
  return new Intl.DateTimeFormat("en-US", {
    timeZone,
    weekday: "long",
    month: "long",
    day: "numeric",
  }).format(now);
}

/** The first letter of a sentence in capitals: "Today at 09:46". */
export function capitalized(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}
