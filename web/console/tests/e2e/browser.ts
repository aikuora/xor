// The people of console's end-to-end test, each a Chromium context of its own, watched for every
// content-security-policy violation the browser reports, as an event or on its console, and for
// every answer of the platform API, which the test then searches; and signing in at Dex.
import type { Browser, BrowserContext, Page, Response } from "playwright";

/** The policy `conductor` sends with console's pages. */
export const POLICY =
  "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; " +
  "connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; " +
  "require-trusted-types-for 'script'; trusted-types 'none'";

/** The cookie a console session lives in. */
export const SESSION_COOKIE = "__Host-xor_session";

/** A message Chromium writes on the console when a policy refuses something. */
const REFUSED = /Content Security Policy|Trusted ?(Type|HTML|Script)/i;

/** What the page calls with each violation it sees. */
const REPORT = "xorReportViolation";

export interface Person {
  context: BrowserContext;
  page: Page;
}

/** What every person's browser met: violations, and the platform API's answers. */
export class Watch {
  readonly violations: string[] = [];
  private readonly reading: Promise<void>[] = [];
  private readonly answers: string[] = [];
  readonly platform: string;

  constructor(platform: string) {
    this.platform = platform;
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
    if (!response.url().startsWith(`${this.platform}/v1/`)) return;
    const status = response.status();
    if (status >= 300 && status < 400) return;
    this.reading.push(
      response.text().then(
        (body) => void this.answers.push(body),
        () => undefined,
      ),
    );
  }

  /** Every answer the platform API gave a browser, once each was read. */
  async platformAnswers(): Promise<string[]> {
    await Promise.all(this.reading);
    return this.answers;
  }
}

/** A Dex user of the local run. */
export interface DexUser {
  email: string;
  password: string;
}

/** Signs in at Dex's password form, which the page is on or is about to reach. */
export async function atDex(page: Page, user: DexUser): Promise<void> {
  await page.locator("input[name=login]").fill(user.email);
  await page.locator("input[name=password]").fill(user.password);
  await page.locator("button[type=submit]").click();
}
