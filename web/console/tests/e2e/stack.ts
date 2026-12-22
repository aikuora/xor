// The local stack of console's end-to-end test: `deploy/local/run.sh` under a Compose project of
// the test's own, with a short console session and a short time for egress to read a model's
// answer, and what it printed; the notes app given its secret; a unit stopped and started again;
// `sandbox`'s process of a project gone once it idled; SQL in either database as PostgreSQL's
// superuser; and every log, row and container configuration the stack holds, with the key file
// platform tokens are signed with, for the search for secrets.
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
  readonly lifetime: string;
  /** How long egress reads a model's answer, as `conductor` and `egress` are both told. */
  readonly modelCallTime: string;

  constructor(name: string, lifetime: string, modelCallTime: string) {
    this.name = name;
    this.lifetime = lifetime;
    this.modelCallTime = modelCallTime;
  }

  /** `run.sh <arguments>` for this stack, with `input` on its standard input; what it printed. */
  async local(args: string[], input = ""): Promise<string> {
    const env = {
      ...process.env,
      XOR_LOCAL_PROJECT: this.name,
      XOR_CONDUCTOR_SESSION_LIFETIME: this.lifetime,
      XOR_MODEL_CALL_TIME: this.modelCallTime,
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
    return readFile(join(ROOT, "target", "local", this.name, "token-keys"), "utf8");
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
