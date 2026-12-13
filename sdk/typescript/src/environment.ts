// Which environment variables a project's own code may read at build: `NODE_ENV` and those named
// `XOR_PUBLIC_*`, each replaced with its value, so no other variable of the builder's machine
// reaches the platform and each version holds one fixed value.

/** The prefix of the variables a project may read. */
export const PUBLIC_PREFIX = "XOR_PUBLIC_";
/** The one other variable a project may read. */
export const NODE_ENV = "NODE_ENV";

/** A node of an ESTree program, as the bundler's parser gives it. */
interface Node {
  readonly type: string;
  readonly start: number;
  readonly end: number;
  readonly [key: string]: unknown;
}

/** A span of the source and the text that replaces it. */
export interface Replacement {
  readonly start: number;
  readonly end: number;
  readonly text: string;
}

/** Why a file cannot be bundled. */
export class EnvironmentError extends Error {}

const ALLOWED = `a project may read only ${NODE_ENV} and variables named ${PUBLIC_PREFIX}*`;

function isNode(value: unknown): value is Node {
  return typeof value === "object" && value !== null && "type" in value && "start" in value;
}

function isIdentifier(value: unknown, name: string): boolean {
  return isNode(value) && value.type === "Identifier" && value["name"] === name;
}

/** The name a member expression reads: `a.name` or `a["name"]`; `undefined` when computed. */
function propertyOf(node: Node): string | undefined {
  const property = node["property"];
  if (!isNode(property)) {
    return undefined;
  }
  if (node["computed"] === false && property.type === "Identifier") {
    return String(property["name"]);
  }
  return property.type === "Literal" && typeof property["value"] === "string"
    ? property["value"]
    : undefined;
}

/** `process.env` or `process["env"]` itself. */
function isProcessEnv(node: Node): boolean {
  return (
    node.type === "MemberExpression" &&
    isIdentifier(node["object"], "process") &&
    propertyOf(node) === "env"
  );
}

/** Whether `node` reads a member of `process.env`, by name or not. */
function readsEnv(node: Node): boolean {
  const object = node["object"];
  return node.type === "MemberExpression" && isNode(object) && isProcessEnv(object);
}

function isAllowed(variable: string): boolean {
  return variable === NODE_ENV || variable.startsWith(PUBLIC_PREFIX);
}

/** The replacement of one read of `process.env`, or why it is refused. */
function replace(
  node: Node,
  file: string,
  environment: Readonly<Record<string, string | undefined>>,
): Replacement {
  const variable = propertyOf(node);
  if (variable === undefined) {
    throw new EnvironmentError(`${file} reads process.env by a computed name: ${ALLOWED}, by name`);
  }
  if (!isAllowed(variable)) {
    throw new EnvironmentError(`${file} reads process.env.${variable}: ${ALLOWED}`);
  }
  const value = environment[variable];
  const text = value === undefined ? "undefined" : JSON.stringify(value);
  return { start: node.start, end: node.end, text };
}

/**
 * Every read of `process.env` in `program`, an ESTree program, replaced with its value from
 * `environment`.
 */
export function replacements(
  program: unknown,
  file: string,
  environment: Readonly<Record<string, string | undefined>>,
): Replacement[] {
  const found: Replacement[] = [];
  const pending: Node[] = isNode(program) ? [program] : [];
  for (let node = pending.pop(); node !== undefined; node = pending.pop()) {
    if (readsEnv(node)) {
      found.push(replace(node, file, environment));
      continue;
    }
    if (isProcessEnv(node)) {
      throw new EnvironmentError(`${file} reads process.env as a whole: ${ALLOWED}, each by name`);
    }
    for (const child of Object.values(node)) {
      pending.push(...(Array.isArray(child) ? child : [child]).filter(isNode));
    }
  }
  return found;
}

/** `code` with each replacement applied. */
export function apply(code: string, found: readonly Replacement[]): string {
  return [...found]
    .sort((left, right) => right.start - left.start)
    .reduce((text, each) => text.slice(0, each.start) + each.text + text.slice(each.end), code);
}
