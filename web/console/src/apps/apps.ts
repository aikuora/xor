// The apps a project trusts: each provider the project trusts, by its issuer, with the client ids
// of the apps whose users sign in there, who added each and when; why a client id cannot be added,
// in the console's words; and what the apps' addresses carry.
import type { Apps } from "../api/generated/platform.ts";
import { capitalized, providerName, whenWords } from "../project/words.ts";

/** An app, known by its client id at its provider. */
export interface TrustedApp {
  clientId: string;
  /** The person who added it. */
  addedBy: string;
  addedAt: string;
}

/** A provider the project trusts, with its apps. */
export interface TrustedIssuer {
  issuer: string;
  apps: TrustedApp[];
}

/** An app at the provider it signs its users in at. */
export interface AppAt {
  issuer: string;
  clientId: string;
}

/** The issuers the platform answered, each with its apps, as the pages draw them. */
export function issuersOf(apps: Apps): TrustedIssuer[] {
  return apps.issuers.map(({ issuer, apps: listed }) => ({
    issuer,
    apps: listed.map((app) => ({
      clientId: app.client_id,
      addedBy: app.added_by,
      addedAt: app.added_at,
    })),
  }));
}

/** As the platform takes a client id: 1 to 255 characters, none of them whitespace or control. */
export const CLIENT_ID_MAX_CHARS = 255;

const UNPRINTABLE = /[\p{White_Space}\p{Cc}]/u;

/**
 * Why a client id cannot be added: `empty` or `malformed`; `listed` when this project lists it at
 * that provider already; and, as the platform answers once the person signed in again, `taken`
 * when another project lists it there, or `platform` when it is the client console signs project
 * admins in with there.
 */
export type Refusal = "empty" | "malformed" | "listed" | "taken" | "platform";

/** Whether `text` is not a client id at all. */
export function shapeRefusal(text: string): Refusal | null {
  if (text.length === 0) return "empty";
  const length = [...text].length;
  return length > CLIENT_ID_MAX_CHARS || UNPRINTABLE.test(text) ? "malformed" : null;
}

/** Why `text` cannot be added at `trusted`'s provider, known before the platform is asked. */
export function addRefusal(text: string, trusted: TrustedIssuer): Refusal | null {
  const shape = shapeRefusal(text);
  if (shape !== null) return shape;
  return trusted.apps.some((app) => app.clientId === text) ? "listed" : null;
}

/** Why `clientId` was refused at `issuer`, in a sentence. */
export function refusalWords(refusal: Refusal, clientId: string, issuer: string): string {
  const provider = providerName(issuer);
  switch (refusal) {
    case "empty":
      return `Enter the app’s client id at ${provider}.`;
    case "malformed":
      return `A client id has no spaces and at most ${CLIENT_ID_MAX_CHARS} characters. Copy it whole from where the app is registered.`;
    case "listed":
      return `${clientId} already signs people in to this project at ${provider}.`;
    case "taken":
      return `Another project already trusts ${clientId} at ${provider}. An app signs its users in to one project only.`;
    case "platform":
      return `${clientId} is how console signs project admins in at ${provider}, not an app. Register the app at ${provider} with a client id of its own.`;
  }
}

/** "Added by you, today at 09:46", or by another project admin. */
export function addedWords(app: TrustedApp, person: string, now: Date): string {
  const who = app.addedBy === person ? "you" : "another project admin";
  return `Added by ${who}, ${whenWords(app.addedAt, now)}`;
}

/** The page's title: how many apps sign people in, and at how many providers. */
export function appsTitle(project: string, issuers: TrustedIssuer[]): string {
  const apps = issuers.reduce((sum, issuer) => sum + issuer.apps.length, 0);
  if (apps === 0) return `No app signs people in to ${project} yet.`;
  const counted = apps === 1 ? "one app" : `${apps} apps`;
  return `${capitalized(counted)} sign${apps === 1 ? "s" : ""} people in to ${project}.`;
}

/** The act the browser came back from: an app added, or one removed. */
export interface Done {
  kind: "added" | "removed";
  app: AppAt;
}

/** What the apps page's address carries: the act just done, and its app. */
export interface DoneSearch {
  done?: Done["kind"];
  issuer?: string;
  client?: string;
}

/** What the page to add an app at carries: its issuer, and what was typed and refused. */
export interface AddSearch {
  issuer?: string;
  client?: string;
  refusal?: "taken" | "platform";
}

const text = (value: unknown): string | undefined =>
  typeof value === "string" && value.length > 0 ? value : undefined;

export function doneSearchOf(search: Record<string, unknown>): DoneSearch {
  const done = search.done === "added" || search.done === "removed" ? search.done : undefined;
  return { done, issuer: text(search.issuer), client: text(search.client) };
}

export function addSearchOf(search: Record<string, unknown>): AddSearch {
  const refusal =
    search.refusal === "taken" || search.refusal === "platform" ? search.refusal : undefined;
  return { issuer: text(search.issuer), client: text(search.client), refusal };
}

/**
 * The act an address says was just done, when the list still shows it: an app added is listed,
 * one removed is not, so an address kept or shared never says what is no longer so.
 */
export function shownDone(search: DoneSearch, issuers: TrustedIssuer[]): Done | null {
  const { done, issuer, client } = search;
  if (done === undefined || issuer === undefined || client === undefined) return null;
  const listed = issuers
    .find((trusted) => trusted.issuer === issuer)
    ?.apps.some((app) => app.clientId === client);
  if (listed === undefined || listed !== (done === "added")) return null;
  return { kind: done, app: { issuer, clientId: client } };
}
