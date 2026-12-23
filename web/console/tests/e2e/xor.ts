// `xor`, the CLI `moon run repo:e2e` builds as target/debug/xor, run in a scratch folder with its
// configuration there too; the operator credential `xor login` keeps in the system's keychain, under
// the stack's address, new each run, is removed by `xor logout` when the test ends. It also deploys
// a copy of the example whose tool says something else, for the measurement of a component
// compiled again; the copy is outside the repository's workspace, which resolves the example's
// SDK, so it links the repository's SDK itself.
import { spawn } from "node:child_process";
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";

import { expect } from "vite-plus/test";

import { ROOT } from "../../../../services/conductor/tests/e2e/stack.ts";

const BINARY = join(ROOT, "target", "debug", "xor");
/** Where the copy of the example is made, and what it leaves out: what its install and its build
 * make. */
const SCRATCH = join(ROOT, "target", "e2e");
const MADE = /(^|\/)(node_modules|\.xor)(\/|$)/;
/** The example's tool whose words the newer version changes, those words, and theirs in it. */
const TOOL = join("tools", "add-note.ts");
const SAID = "the notes API answered";
const SAID_NEWER = "the notes API refused the note, answering";

export class Xor {
  readonly folder: string;
  readonly platform: string;

  constructor(folder: string, platform: string) {
    this.folder = folder;
    this.platform = platform;
  }

  /** A scratch folder of its own, emptied first. */
  static async in(folder: string, platform: string): Promise<Xor> {
    await rm(folder, { recursive: true, force: true });
    await mkdir(folder, { recursive: true });
    return new Xor(folder, platform);
  }

  /** `xor <args>` with `input` on its standard input; both streams, or a failure naming them. */
  run(args: string[], input = ""): Promise<string> {
    const child = spawn(BINARY, args, {
      cwd: this.folder,
      env: { ...process.env, XDG_CONFIG_HOME: join(this.folder, "config") },
    });
    let output = "";
    child.stdout.on("data", (chunk) => (output += String(chunk)));
    child.stderr.on("data", (chunk) => (output += String(chunk)));
    child.stdin.end(input);
    return new Promise((resolve, reject) => {
      child.on("error", reject);
      child.on("close", (code) =>
        code === 0 ? resolve(output) : reject(new Error(`xor ${args[0]} failed: ${output}`)),
      );
    });
  }

  async login(credential: string): Promise<void> {
    await this.run(["login", "--operator", this.platform], `${credential}\n`);
  }

  async logout(): Promise<void> {
    await this.run(["logout", "--operator", this.platform]);
  }

  /** Creates a project trusting `issuer`, its client secret on standard input: its id and its
   * invitation link. */
  async createProject(
    name: string,
    issuer: string,
    client: { id: string; secret: string },
  ): Promise<{ id: string; invitation: string }> {
    const args = ["projects", "create", name, "--oidc", issuer, "--client-id", client.id];
    const printed = await this.run(args, `${client.secret}\n`);
    if (printed.includes(client.secret)) throw new Error("xor printed the client secret");
    const kept: unknown = JSON.parse(
      await readFile(join(this.folder, "xor/.xor/project.json"), "utf8"),
    );
    const id = idOf(kept, this.platform);
    const invitation = printed.match(/\S+\/console\/\S+\/invitations\/\S+/)?.[0];
    if (invitation === undefined) throw new Error(`xor printed no invitation: ${printed}`);
    return { id, invitation };
  }

  /** Deploys the project in `folder` as a new version of `project`: what xor printed. */
  async deploy(folder: string, project: string): Promise<string> {
    return this.run(["deploy", folder, "--platform", this.platform, "--project", project]);
  }
}

/** The project's id `project.json` keeps for the platform. */
function idOf(kept: unknown, platform: string): string {
  if (typeof kept === "object" && kept !== null && "projects" in kept) {
    const projects: unknown = kept.projects;
    if (typeof projects === "object" && projects !== null && platform in projects) {
      const id: unknown = Object.entries(projects).find(([key]) => key === platform)?.[1];
      if (typeof id === "string") return id;
    }
  }
  throw new Error(`project.json keeps no project for ${platform}`);
}

/** A copy of `example` in a new folder, which links the repository's SDK and installs the rest
 * from pnpm's store as the workspace does, asking the registry only for what the store lacks. */
async function copied(example: string): Promise<string> {
  await mkdir(SCRATCH, { recursive: true });
  const copy = await mkdtemp(join(SCRATCH, "notes-changed-"));
  await cp(example, copy, {
    recursive: true,
    filter: (source) => !MADE.test(source.slice(example.length)),
  });
  const manifest = join(copy, "package.json");
  const declared = JSON.parse(await readFile(manifest, "utf8")) as {
    dependencies: Record<string, string>;
  };
  declared.dependencies["@aikuora/xor"] = `link:${join(ROOT, "sdk", "typescript")}`;
  await writeFile(manifest, JSON.stringify(declared));
  await writeFile(join(copy, ".npmrc"), "prefer-offline=true\n");
  return copy;
}

/** Deploys a copy of the example whose tool's code says something else, its declarations the
 * same, as a new version of `project` that waits for no project admin. */
export async function changedDeployed(xor: Xor, example: string, project: string): Promise<void> {
  const copy = await copied(example);
  try {
    const tool = join(copy, TOOL);
    const code = await readFile(tool, "utf8");
    expect(code).toContain(SAID);
    await writeFile(tool, code.replace(SAID, SAID_NEWER));
    expect(await xor.deploy(copy, project)).toContain("No change waits for a project admin.");
  } finally {
    await rm(copy, { recursive: true, force: true });
  }
}
