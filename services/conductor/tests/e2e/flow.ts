// What every end-to-end flow of the package shares: its steps, each a test of its own named for the
// user it acts as, going on from where the one before left the stack, so once one fails every later
// one fails naming it; its measurements, run only with XOR_E2E_MEASURE=1; what `run.sh up` printed,
// by label; SQL literals; a provider's client secret sealed for `vault` and stored, as `xor
// projects create` does; and a fixture deployed through the deploy API and read once built.
import { expect, it } from "vite-plus/test";

import { bundle } from "./bundle.ts";
import type { Fixture } from "./bundle.ts";
import { readVersion, uploadVersion } from "./generated/deploy.ts";
import type { Version } from "./generated/deploy.ts";
import { sealProviderSecret, storeProviderSecret } from "./generated/operation.ts";
import { sealed } from "./seal.ts";
import type { Sent } from "./send.ts";
import type { Printed } from "./stack.ts";

/** How long a version may take to build: compiled with ComponentizeJS and its manifest read. */
const BUILD_MS = 120_000;
/** How often to read a building version again. */
const LOOK_MS = 500;

/** The value `run.sh up` printed for `label`. */
export function value(printed: Printed, label: string): string {
  const found = printed.get(label);
  if (found === undefined) throw new Error(`run.sh up printed no ${label}`);
  return found;
}

/** `text` as a literal of PostgreSQL's SQL. */
export function literal(text: string): string {
  return `'${text.replaceAll("'", "''")}'`;
}

/** The steps and measurements of a flow over the run `current` answers once the stack started. */
export function flow<R>(current: () => R | undefined): {
  step(name: string, act: (run: R) => Promise<void>): void;
  measure(name: string, act: (run: R) => Promise<void>): void;
} {
  let failed: string | undefined;
  const started = (): R => {
    const run = current();
    if (run === undefined) throw new Error("the stack did not start");
    if (failed !== undefined) throw new Error(`an earlier step failed: ${failed}`);
    return run;
  };
  return {
    step(name, act) {
      it(name, async () => {
        const run = started();
        try {
          await act(run);
        } catch (error) {
          failed = name;
          throw error;
        }
      });
    },
    measure(name, act) {
      it.runIf(process.env.XOR_E2E_MEASURE === "1")(name, async () => act(started()));
    },
  };
}

/** A provider a project trusts, and the platform's client there with its secret. */
export interface Trusted {
  readonly issuer: string;
  readonly clientId: string;
  readonly secret: string;
}

/** Seals the platform's client secret at `trusted` for `vault` with the key the operator is
 * answered, as `xor projects create` does, and stores it for `project`. */
export async function secretStored(as: Sent, project: string, trusted: Trusted): Promise<void> {
  const { issuer, secret } = trusted;
  const sealing = await sealProviderSecret(project, { issuer }, as);
  if (sealing.status !== 200) throw new Error(`sealProviderSecret answered ${sealing.status}`);
  const what = { project, purpose: "oidc-client", name: issuer } as const;
  const body = { issuer, sealed: await sealed(secret, what, sealing.data) };
  expect((await storeProviderSecret(project, body, as)).status).toBe(201);
}

/** Where a deployer uploads: the platform, the project and its deploy credential. */
export interface Deployer {
  readonly platform: string;
  readonly project: string;
  readonly credential: string;
}

/** Uploads `fixture`'s bundle with the deploy credential, and reads its version once built. */
export async function deployed(at: Deployer, fixture: Fixture): Promise<Version> {
  const by = { platform: at.platform, bearer: at.credential };
  const uploaded = await uploadVersion(at.project, { bundle: bundle(fixture) }, by);
  if (uploaded.status !== 202) throw new Error(`uploadVersion answered ${uploaded.status}`);
  let read: Version | undefined;
  await expect
    .poll(
      async () => {
        const answer = await readVersion(at.project, uploaded.data.version, by);
        if (answer.status !== 200) throw new Error(`readVersion answered ${answer.status}`);
        read = answer.data;
        return read.state;
      },
      { timeout: BUILD_MS, interval: LOOK_MS },
    )
    .not.toBe("building");
  if (read === undefined) throw new Error("the version was never read");
  return read;
}
