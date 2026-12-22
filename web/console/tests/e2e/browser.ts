// The people of console's end-to-end test, each a Chromium context of its own, watched for every
// content-security-policy violation the browser reports, as an event or on its console, and for
// every answer of the platform API and of the notes app's server, which the test then searches; and
// signing in at Dex.
import type { Browser, BrowserContext, Page, Response } from "playwright";

/** The policy `conductor` sends with console's pages. */
export const POLICY =
  "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; " +
  "connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; " +
  "require-trusted-types-for 'script'; trusted-types 'none'";

/** The cookie a console session lives in. */
export const SESSION_COOKIE = "__Host-xor_session";

/** An ID token or an access token, as Dex and the platform sign them: a JSON Web Token. */
export const TOKEN = /eyJ[\w-]+\.eyJ[\w-]+\./;

/** A message Chromium writes on the console when a policy refuses something. */
const REFUSED = /Content Security Policy|Trusted ?(Type|HTML|Script)/i;

/** What the page calls with each violation it sees. */
const REPORT = "xorReportViolation";

export interface Person {
  context: BrowserContext;
  page: Page;
}

/** What every person's browser met: violations, and the answers of the platform API and of the
 * notes app's own routes. */
export class Watch {
  readonly violations: string[] = [];
  private readonly unread = new Set<Response>();
  private readonly kept: string[] = [];
  readonly platform: string;
  /** The notes app's address, as a browser reaches it. */
  readonly app: string;

  constructor(platform: string, app: string) {
    this.platform = platform;
    this.app = app;
  }

  /** A new person, in a context of their own, watched from their first page on. */
  async person(browser: Browser): Promise<Person> {
    const context = await browser.newContext();
    await context.exposeBinding(REPORT, (_source, text: unknown) => {
      this.violations.push(String(text));
    });
    await context.addInitScript((name: string) => {
      document.addEventListener("securitypolicyviolation", (event) => {
        const report: unknown = Reflect.get(window, name);
        if (typeof report === "function") {
          report(`${event.violatedDirective} ${event.blockedURI} at ${event.sourceFile}`);
        }
      });
    }, REPORT);
    context.on("console", (message) => {
      if (REFUSED.test(message.text())) this.violations.push(message.text());
    });
    context.on("response", (response) => this.keep(response));
    return { context, page: await context.newPage() };
  }

  private keep(response: Response): void {
    const url = response.url();
    if (!url.startsWith(`${this.platform}/v1/`) && !url.startsWith(`${this.app}/api/`)) return;
    const status = response.status();
    if (status >= 300 && status < 400) return;
    // The app's stream of events ends only with its page, so it is never read whole; what it
    // relays is the session's events, which the search reads where the platform keeps them.
    if ((response.headers()["content-type"] ?? "").startsWith("text/event-stream")) return;
    this.unread.add(response);
    void response
      .text()
      .then(
        (body) => void this.kept.push(body),
        () => undefined,
      )
      .finally(() => this.unread.delete(response));
  }

  /** Every answer the platform API and the notes app's routes gave a browser that it has read
   * whole so far; `unreadAnswers` names those still loading. */
  answers(): string[] {
    return this.kept;
  }

  /** The answers whose body the browser never loaded whole, each as its request's method and
   * address, and its status. */
  unreadAnswers(): string[] {
    return [...this.unread].map(
      (response) => `${response.request().method()} ${response.url()} ${response.status()}`,
    );
  }
}

/** A Dex user of the local run. */
export interface DexUser {
  email: string;
  password: string;
}

/** What a script of the page reads: its cookies, and its local and session storage. */
export async function readable(page: Page): Promise<string> {
  return page.evaluate(() =>
    [
      document.cookie,
      JSON.stringify({ ...localStorage }),
      JSON.stringify({ ...sessionStorage }),
    ].join(" "),
  );
}

/** Signs in at Dex's password form, which the page is on or is about to reach. */
export async function atDex(page: Page, user: DexUser): Promise<void> {
  await page.locator("input[name=login]").fill(user.email);
  await page.locator("input[name=password]").fill(user.password);
  await page.locator("button[type=submit]").click();
}
