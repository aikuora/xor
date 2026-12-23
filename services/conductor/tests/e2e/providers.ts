// A sign-in's round trip through a provider, made over HTTP with no browser, as a browser makes
// it: each redirect read and followed by hand, with the cookies each origin set sent back to it, up
// to the platform's callback, which the provider sends the browser to with its code. The team
// issuer signs in the person `login_hint` names at once; Dex shows its password form, which is
// posted with the person's email and password.
import type { DexUser } from "./app.ts";

/** The most redirects one round trip follows before it is taken as a loop. */
const HOPS = 12;
/** Dex's password form: where it posts, and the field it takes the email in. */
const FORM_ACTION = /<form[^>]*action="([^"]*)"/;
const LOGIN_FIELD = /name="login"/;

/** The cookies each origin set, sent back with every request to that origin. */
export class Jar {
  private readonly kept = new Map<string, Map<string, string>>();

  /** `fetch` of `url`, its redirect read and not followed, with this jar's cookies. */
  async fetch(url: string, init: RequestInit = {}): Promise<Response> {
    const { origin } = new URL(url);
    const headers = new Headers(init.headers);
    const cookies = [...(this.kept.get(origin) ?? new Map<string, string>())];
    if (cookies.length > 0) {
      headers.set("cookie", cookies.map(([name, value]) => `${name}=${value}`).join("; "));
    }
    const answer = await fetch(url, { ...init, headers, redirect: "manual" });
    for (const line of answer.headers.getSetCookie()) {
      const [pair = ""] = line.split(";");
      const at = pair.indexOf("=");
      if (at <= 0) continue;
      const jar = this.kept.get(origin) ?? new Map<string, string>();
      jar.set(pair.slice(0, at).trim(), pair.slice(at + 1).trim());
      this.kept.set(origin, jar);
    }
    return answer;
  }
}

/** Where an answer sends the browser, against the address it answered. */
export function locationOf(answer: Response, from: string): string {
  const location = answer.headers.get("location");
  if (location === null) throw new Error(`${from} answered ${answer.status}, with no redirect`);
  return new URL(location, from).toString();
}

/** A provider's part of a sign-in: from its authorization request, through whatever it asks of
 * the person, to the address it sends the browser back to. */
export type Provider = (jar: Jar, authorization: string, back: string) => Promise<string>;

/** Follows `from`'s redirects until one leads to `back`, posting Dex's password form as `user`
 * when it is shown. */
async function walked(jar: Jar, from: string, back: string, user?: DexUser): Promise<string> {
  let at = from;
  for (let hop = 0; hop < HOPS; hop += 1) {
    if (at.startsWith(back)) return at;
    const answer = await jar.fetch(at);
    if (answer.status >= 300 && answer.status < 400) {
      at = locationOf(answer, at);
      continue;
    }
    const page = await answer.text();
    const action = FORM_ACTION.exec(page)?.[1];
    if (answer.status !== 200 || user === undefined || action === undefined) {
      throw new Error(`${at} answered ${answer.status}: ${page.slice(0, 200)}`);
    }
    if (!LOGIN_FIELD.test(page)) throw new Error(`${at} shows a form that is not Dex's login`);
    const form = new URLSearchParams({ login: user.email, password: user.password });
    const posted = await jar.fetch(new URL(action.replaceAll("&amp;", "&"), at).toString(), {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded" },
      body: form,
    });
    at = locationOf(posted, at);
  }
  throw new Error(`a sign-in from ${from} never came back to ${back}`);
}

/** The team issuer, which signs in at once the person the request's `login_hint` names. */
export const teamIssuer: Provider = (jar, authorization, back) => walked(jar, authorization, back);

/** Dex, at its password form, as `user`. */
export function dex(user: DexUser): Provider {
  return (jar, authorization, back) => walked(jar, authorization, back, user);
}
