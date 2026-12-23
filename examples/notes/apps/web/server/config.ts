// What the app's server is told by its environment, checked once at start so it never runs with a
// setting it cannot use: its own address, the platform and project it talks to, the provider it
// signs people in at with its client id and secret there, and the file that holds the secret the
// project admin was shown when they added the app.
import { readFileSync } from "node:fs";
import { join } from "node:path";

/** The server's own folder's parent, which holds the built pages in `dist/`. */
const APP = join(import.meta.dirname, "..");

/** The port the server listens on when `NOTES_PORT` is not set. */
const DEFAULT_PORT = 8080;

/** The hosts a browser may reach over plain HTTP: only this machine's, as in a local run. */
const LOOPBACK = new Set(["localhost", "127.0.0.1", "[::1]"]);

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export interface Config {
  /** The app's origin as a browser reaches it, such as `https://notes.acme.example`. */
  readonly address: URL;
  readonly port: number;
  /** The platform's address, such as `https://xor.acme.example`. */
  readonly platform: string;
  /** The project's id. */
  readonly project: string;
  /** The provider's issuer, exactly as its ID tokens name it. */
  readonly issuer: URL;
  /**
   * Where this server reaches the issuer's origin, when it cannot reach it at the issuer's own,
   * as inside Compose; the issuer's own origin otherwise.
   */
  readonly issuerBase: URL;
  /** The provider's name, as the sign-in button says it: "Google". */
  readonly provider: string;
  /** The app's client id at the provider, which the project lists. */
  readonly clientId: string;
  /** The app's secret at the provider. */
  readonly clientSecret: string;
  /** The file that holds the secret the project admin was shown, read at each exchange. */
  readonly appSecretFile: string;
  /** The built pages. */
  readonly assets: string;
}

/** A setting the server cannot start with. */
export class ConfigError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "ConfigError";
  }
}

type Environment = Readonly<Record<string, string | undefined>>;

function required(env: Environment, name: string): string {
  const value = env[name]?.trim();
  if (value === undefined || value === "") throw new ConfigError(`${name} is not set`);
  return value;
}

/** An address a browser goes to: https, or plain HTTP only on this machine, as in a local run. */
function browsed(env: Environment, name: string): URL {
  const parsed = reached(env, name, required(env, name));
  if (parsed.protocol === "http:" && !LOOPBACK.has(parsed.hostname)) {
    throw new ConfigError(`${name} must be https, or http on this machine: ${parsed.href}`);
  }
  return parsed;
}

/** An address only this server reaches, which may be plain HTTP on a private network. */
function reached(env: Environment, name: string, text: string): URL {
  if (!URL.canParse(text)) throw new ConfigError(`${name} is not an address: ${text}`);
  const parsed = new URL(text);
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
    throw new ConfigError(`${name} is not an http or https address: ${text}`);
  }
  return parsed;
}

function port(env: Environment): number {
  const text = env.NOTES_PORT?.trim();
  if (text === undefined || text === "") return DEFAULT_PORT;
  const value = Number(text);
  if (!Number.isInteger(value) || value < 1 || value > 65535) {
    throw new ConfigError(`NOTES_PORT is not a port: ${text}`);
  }
  return value;
}

function secretIn(env: Environment, name: string): string {
  const file = required(env, name);
  let secret: string;
  try {
    secret = readFileSync(file, "utf8").trim();
  } catch {
    throw new ConfigError(`${name} names a file that cannot be read: ${file}`);
  }
  if (secret === "") throw new ConfigError(`${name} names an empty file: ${file}`);
  return secret;
}

/** The origin the server reaches the issuer at: one of its own, or the issuer's. */
function base(env: Environment, issuer: URL): URL {
  const text = env.NOTES_ISSUER_BASE?.trim();
  if (text === undefined || text === "") return new URL(issuer.origin);
  return new URL(reached(env, "NOTES_ISSUER_BASE", text).origin);
}

/** The configuration `env` gives, or a `ConfigError` saying the first setting that is wrong. */
export function configOf(env: Environment): Config {
  const project = required(env, "NOTES_PROJECT");
  if (!UUID.test(project)) throw new ConfigError(`NOTES_PROJECT is not a project's id: ${project}`);
  const issuer = browsed(env, "NOTES_ISSUER");
  return {
    address: new URL(browsed(env, "NOTES_ADDRESS").origin),
    port: port(env),
    platform: reached(env, "NOTES_PLATFORM", required(env, "NOTES_PLATFORM")).origin,
    project: project.toLowerCase(),
    issuer,
    issuerBase: base(env, issuer),
    provider: required(env, "NOTES_PROVIDER"),
    clientId: required(env, "NOTES_CLIENT_ID"),
    clientSecret: secretIn(env, "NOTES_CLIENT_SECRET_FILE"),
    appSecretFile: required(env, "NOTES_APP_SECRET_FILE"),
    assets: env.NOTES_ASSETS?.trim() || join(APP, "dist"),
  };
}
