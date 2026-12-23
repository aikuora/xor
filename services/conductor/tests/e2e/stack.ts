// The local stack of an end-to-end test: `deploy/local/run.sh` under a Compose project of the
// test's own, with, when the test asks, a short console session, a short time for egress to read a
// model's answer and the governance clients the installer registers, and what it printed; the
// notes app given its secret; a unit stopped and started again; `sandbox`'s process of a project
// gone once it idled; SQL in either database as PostgreSQL's superuser; every log, row and
// container configuration the stack holds, with the files of the keys it made, for the search for
// secrets; and `probe.mjs` run by Node where an attacker stands: a container of its own on one of
// the stack's networks, or `sandbox`'s container as a user.
import { execFile } from "node:child_process";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { promisify } from "node:util";

const run = promisify(execFile);

/** The repository's root, four folders above this one. */
export const ROOT = join(import.meta.dirname, "..", "..", "..", "..");

/** Big enough for every log and both databases' dumps. */
const OUTPUT_BYTES = 256 * 1024 * 1024;

/** How often to look again for a project's process in `sandbox`, in milliseconds. */
const PROCESS_LOOK = 1_000;

/** The image the notes API and the app run in, which the stack pulled, whose Node runs a probe. */
const NODE_IMAGE = "node:26.15.0-trixie-slim";
/** The image PostgreSQL runs in, whose `psql` connects as an attacker on its network would. */
const POSTGRES_IMAGE = "postgres:18-alpine";
/** The checks `probe.mjs` runs, read from its standard input. */
const PROBE = join(import.meta.dirname, "probe.mjs");
/** Where `sandbox`'s container mounts the installation's authority. */
const SANDBOX_AUTHORITY = "/run/secrets/ca";

/** One check of `probe.mjs`: what it tries, and where. */
export interface Check {
  try:
    | "plain"
    | "handshake"
    | "fetched"
    | "reached"
    | "named"
    | "read"
    | "opened"
    | "listed"
    | "processes";
  host?: string;
  port?: number;
  name?: string;
  trusted?: boolean;
  version?: string;
  path?: string;
}

/** Every process's command line in a container, one per line, as no `ps` is in its image. */
const COMMAND_LINES =
  "for line in /proc/[0-9]*/cmdline; do tr '\\0' ' ' < \"$line\"; echo; done 2>/dev/null; true";

/** What `run.sh up` printed as `label: value` lines, by label. */
export type Printed = ReadonlyMap<string, string>;

function printedOf(text: string): Printed {
  const values = new Map<string, string>();
  for (const line of text.split("\n")) {
    const at = line.indexOf(": ");
    if (at > 0) values.set(line.slice(0, at).trim(), line.slice(at + 2).trim());
  }
  return values;
}

export class Stack {
  readonly name: string;
  /** How long a console session lasts; empty, conductor's own. */
  readonly lifetime: string;
  /** How long egress reads a model's answer, as `conductor` and `egress` are both told; empty,
   * their own. */
  readonly modelCallTime: string;
  /** The governance clients conductor is installed with, as their JSON list; empty, none. */
  readonly clients: string;

  constructor(name: string, lifetime = "", modelCallTime = "", clients = "") {
    this.name = name;
    this.lifetime = lifetime;
    this.modelCallTime = modelCallTime;
    this.clients = clients;
  }

  /** `run.sh <arguments>` for this stack, with `input` on its standard input; what it printed. */
  async local(args: string[], input = ""): Promise<string> {
    const env = {
      ...process.env,
      XOR_LOCAL_PROJECT: this.name,
      XOR_CONDUCTOR_SESSION_LIFETIME: this.lifetime,
      XOR_MODEL_CALL_TIME: this.modelCallTime,
      XOR_CONDUCTOR_GOVERNANCE_CLIENTS: this.clients,
    };
    const running = run("sh", ["deploy/local/run.sh", ...args], {
      cwd: ROOT,
      env,
      maxBuffer: OUTPUT_BYTES,
    });
    running.child.stdin?.end(input);
    return (await running).stdout;
  }

  /** Starts the stack; what `run.sh up` printed, the operator's credential among it. */
  async up(): Promise<Printed> {
    return printedOf(await this.local(["up"]));
  }

  /** Gives the notes app the secret console showed when it was added to `project`, on
   * `run.sh app-secret`'s input as a project admin gives it, and waits for the app to start. */
  async appSecret(project: string, secret: string): Promise<void> {
    await this.local(["app-secret", project], `${secret}\n`);
  }

  /** The file conductor reads the keys it signs platform tokens with from, as `up` wrote it. */
  async tokenKeys(): Promise<string> {
    return this.secret("token-keys");
  }

  /** The file `file` of the keys `up` made for the stack, a path below their folder. */
  async secret(file: string): Promise<string> {
    return readFile(this.secretPath(file), "utf8");
  }

  private secretPath(file: string): string {
    return join(ROOT, "target", "local", this.name, file);
  }

  /** What each of `checks` met, run by Node in a container of its own on the stack's network
   * `network`, beside the units, trusting the installation's authority where a check does. */
  async probeOn(network: string, checks: Check[]): Promise<unknown[]> {
    const authority = `${this.secretPath("keys/ca.pem")}:/ca.pem:ro`;
    const on = ["--network", `${this.name}_${network}`, "-v", authority];
    const probe = ["node", "--input-type=module", "-", JSON.stringify({ ca: "/ca.pem", checks })];
    return this.probed(["run", "--rm", "-i", ...on, NODE_IMAGE, ...probe]);
  }

  /** What each of `checks` met, run by Node in `sandbox`'s container as `user`, `<uid>:<gid>`. */
  async probeInSandbox(user: string, checks: Check[]): Promise<unknown[]> {
    const asked = JSON.stringify({ ca: SANDBOX_AUTHORITY, checks });
    const probe = ["node", "--input-type=module", "-", asked];
    return this.probed(["exec", "-i", "--user", user, this.container("sandbox"), ...probe]);
  }

  private async probed(args: string[]): Promise<unknown[]> {
    const running = run("docker", args, { maxBuffer: OUTPUT_BYTES });
    running.child.stdin?.end(await readFile(PROBE, "utf8"));
    const { stdout } = await running;
    return JSON.parse(stdout) as unknown[];
  }

  /** What `psql` met connecting as `connection` says from a container of its own on the stack's
   * database network, the authority at `/ca.pem`: `answered` and its rows, or `refused` and why. */
  async psqlOn(connection: string): Promise<string> {
    const authority = `${this.secretPath("keys/ca.pem")}:/ca.pem:ro`;
    const on = ["--network", `${this.name}_database`, "-v", authority];
    const psql = ["psql", "-w", "-X", "-A", "-t", "-c", "SELECT 1", connection];
    try {
      const { stdout } = await run("docker", ["run", "--rm", ...on, POSTGRES_IMAGE, ...psql]);
      return `answered ${stdout.trim()}`;
    } catch (error) {
      return `refused: ${String(Reflect.get(Object(error), "stderr"))}`;
    }
  }

  /** `service`'s address on the stack's network `network`. */
  async address(service: string, network: string): Promise<string> {
    const format = `{{(index .NetworkSettings.Networks "${this.name}_${network}").IPAddress}}`;
    const { stdout } = await run("docker", ["inspect", "-f", format, this.container(service)]);
    return stdout.trim();
  }

  /** Removes the stack. */
  async down(): Promise<void> {
    await this.local(["down"]);
  }

  async port(name: string): Promise<number> {
    const ports = printedOf((await this.local(["ports"])).replaceAll("=", ": "));
    const port = Number(ports.get(name));
    if (!Number.isInteger(port)) throw new Error(`local:ports printed no ${name} port`);
    return port;
  }

  private container(service: string): string {
    return `${this.name}-${service}-1`;
  }

  /** Stops a unit as its container's stop does, letting it end. */
  async stop(service: string): Promise<void> {
    await run("docker", ["stop", this.container(service)]);
  }

  /** Kills a unit at once, as a crash would, mid-way through whatever it does. */
  async kill(service: string): Promise<void> {
    await run("docker", ["kill", this.container(service)]);
  }

  /** Starts a stopped unit again, with its configuration as it was. */
  async start(service: string): Promise<void> {
    await run("docker", ["start", this.container(service)]);
  }

  /** Waits, at most `within` milliseconds, until `sandbox` runs no process of `project`, as once
   * it has been idle long enough to exit. */
  async idled(project: string, within: number): Promise<void> {
    const listed = ["exec", this.container("sandbox"), "sh", "-c", COMMAND_LINES];
    const until = Date.now() + within;
    while (Date.now() < until) {
      const { stdout } = await run("docker", listed);
      if (!stdout.includes(`project ${project}`)) return;
      await new Promise((looked) => setTimeout(looked, PROCESS_LOOK));
    }
    throw new Error(`sandbox's process of ${project} still runs after ${within} ms`);
  }

  /** Runs SQL in `database`, `postgres` for conductor's or `vault`, as the superuser. */
  async sql(database: string, statement: string): Promise<string> {
    const psql = ["psql", "-U", "postgres", "-d", database, "-X", "-A", "-t", "-v"];
    const args = ["exec", this.container("postgres"), ...psql, "ON_ERROR_STOP=1", "-c", statement];
    const { stdout } = await run("docker", args, { maxBuffer: OUTPUT_BYTES });
    return stdout.trim();
  }

  /** Every row of `database`, as `pg_dump` writes it. */
  async dump(database: string): Promise<string> {
    const args = ["exec", this.container("postgres"), "pg_dump", "-U", "postgres", "-d", database];
    const { stdout } = await run("docker", [...args, "--data-only"], { maxBuffer: OUTPUT_BYTES });
    return stdout;
  }

  /** The name of every container of the stack, running or not. */
  private async containers(): Promise<string[]> {
    const filter = `label=com.docker.compose.project=${this.name}`;
    const listed = await run("docker", ["ps", "-a", "--filter", filter, "--format", "{{.Names}}"]);
    return listed.stdout.split("\n").filter(Boolean);
  }

  /** Every container's log, by its name, and OpenBao's audit log. */
  async logs(): Promise<Map<string, string>> {
    const logs = new Map<string, string>();
    for (const name of await this.containers()) {
      const { stdout, stderr } = await run("docker", ["logs", name], { maxBuffer: OUTPUT_BYTES });
      logs.set(name, stdout + stderr);
    }
    const audit = ["exec", this.container("openbao"), "cat", "/openbao/logs/audit.log"];
    logs.set("openbao audit log", (await run("docker", audit, { maxBuffer: OUTPUT_BYTES })).stdout);
    return logs;
  }

  /** Every container's configuration as Docker keeps it, its environment and mounts among it, by
   * its name. */
  async configurations(): Promise<Map<string, string>> {
    const configurations = new Map<string, string>();
    for (const name of await this.containers()) {
      const { stdout } = await run("docker", ["inspect", name], { maxBuffer: OUTPUT_BYTES });
      configurations.set(name, stdout);
    }
    return configurations;
  }
}
