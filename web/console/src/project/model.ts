// What the platform API's answers mean for the person: each external system the AI reaches, with
// what it may do there, what waits for a project admin and where its key stands; what needs the
// person; which of the overview's moments the project is in; and each key a project admin enters,
// a connector's or a declared model provider's. Pure, so each rule is tested.
import type {
  Change,
  ConnectorCredential,
  Grant,
  ModelProviderKey,
} from "../api/generated/platform.ts";
import type { KeyTarget } from "../sealing/info.ts";
import type { ProjectData } from "./data.ts";
import { MODEL_KEY_WORDS, credentialWords } from "./words.ts";

/** One endpoint of a system, as the version declares it or as it was approved. */
export interface Endpoint {
  connector: string;
  name: string;
  method: string;
  path: string;
  effect: string;
  facts: Record<string, string>;
}

/** What the AI may do, or asks to do, in a system: one tool's use of one endpoint. */
export interface Action {
  tool: string;
  /** The builder's words for the tool, as deployed; `null` when the newest version lacks it. */
  description: string | null;
  endpoint: Endpoint;
  /** The Grant that allows it, once approved. */
  grant: string | null;
}

export type KeyState = "live" | "revoked" | "none";
/** How the AI reaches a system: as `ConnectionMap` draws its line. */
export type Reach = "live" | "waiting" | "blocked" | "pending" | "off";

export interface System {
  name: string;
  host: string | null;
  credential: string | null;
  key: ConnectorCredential | null;
  keyState: KeyState;
  /** What a project admin approved and still applies. */
  actions: Action[];
  /** What the newest version asks here and waits for a project admin. */
  waiting: Action[];
  reach: Reach;
}

/**
 * A key a project admin enters, replaces and revokes, as its card draws it: a connector's
 * credential or a declared model provider's key, never a character of the key itself.
 */
export interface Keyed {
  target: KeyTarget;
  /** The key as a person names it: "API token", "API key". */
  words: string;
  state: KeyState;
  /** The key's id; while revoked, its revocation's, which is followed until it is confirmed. */
  id: string | null;
  enteredBy: string | null;
  enteredAt: string | null;
}

/** A declared model provider's key, named by the provider's name and kind. */
export type ModelKeyed = Keyed & { target: Extract<KeyTarget, { purpose: "model" }> };

export type Need =
  | { kind: "review"; version: number; changes: number; systems: string[] }
  | { kind: "key"; system: string; revoked: boolean };

export type Moment = "empty" | "first" | "needs" | "normal";

type ConnectorChange = Extract<Change, { kind: "connector" }>;
type EndpointChange = Extract<Change, { kind: "endpoint" }>;
type ToolChange = Extract<Change, { kind: "tool" }>;

const changesOf = (project: ProjectData): Change[] => project.waiting?.changes ?? [];

function connectorChanges(project: ProjectData): ConnectorChange[] {
  return changesOf(project).filter(
    (change): change is ConnectorChange => change.kind === "connector",
  );
}

function endpointChanges(project: ProjectData): EndpointChange[] {
  return changesOf(project).filter(
    (change): change is EndpointChange => change.kind === "endpoint",
  );
}

function toolChanges(project: ProjectData): ToolChange[] {
  return changesOf(project).filter((change): change is ToolChange => change.kind === "tool");
}

/** A use as the project format writes it, `connector.endpoint`, split. */
export function splitUse(use: string): { connector: string; name: string } {
  const at = use.indexOf(".");
  return at < 0
    ? { connector: use, name: "" }
    : { connector: use.slice(0, at), name: use.slice(at + 1) };
}

const fromGrant = (grant: Grant): Endpoint => ({
  connector: grant.connector,
  name: grant.endpoint,
  method: grant.method,
  path: grant.path,
  effect: grant.effect,
  facts: grant.facts,
});

/** The endpoint `use` names: as the version changes it, else as it was approved. */
function endpointOf(project: ProjectData, use: string): Endpoint {
  const { connector, name } = splitUse(use);
  const changed = endpointChanges(project).find(
    (change) => change.connector === connector && change.name === name,
  );
  if (changed) {
    const { method, path, effect, facts } = changed;
    return { connector, name, method, path, effect, facts };
  }
  const granted = project.grants.find(
    (grant) => grant.connector === connector && grant.endpoint === name,
  );
  if (granted) return fromGrant(granted);
  return { connector, name, method: "", path: "", effect: "", facts: {} };
}

/** Whether the tool's use of `use` waits for a project admin in the newest version. */
function waits(project: ProjectData, tool: string, use: string): boolean {
  const { connector, name } = splitUse(use);
  return (
    toolChanges(project).some((change) => change.name === tool && change.uses.includes(use)) ||
    endpointChanges(project).some(
      (change) => change.connector === connector && change.name === name,
    ) ||
    connectorChanges(project).some((change) => change.name === connector)
  );
}

/** Every use the newest version asks for that waits, each as an action. */
export function waitingActions(project: ProjectData): Action[] {
  const tools = project.waiting?.tools ?? [];
  return tools.flatMap((tool) =>
    tool.uses
      .filter((use) => waits(project, tool.name, use))
      .map((use) => ({
        tool: tool.name,
        description: tool.description,
        endpoint: endpointOf(project, use),
        grant: null,
      })),
  );
}

function approvedActions(project: ProjectData): Action[] {
  return project.grants
    .filter((grant) => grant.applies)
    .map((grant) => ({
      tool: grant.tool,
      description:
        project.waiting?.tools.find((tool) => tool.name === grant.tool)?.description ?? null,
      endpoint: fromGrant(grant),
      grant: grant.id,
    }));
}

/** The names of every system the project knows, in the order the platform lists connectors. */
function systemNames(project: ProjectData): string[] {
  const names = [
    ...project.connectors.map((connector) => connector.connector),
    ...project.grants.map((grant) => grant.connector),
    ...connectorChanges(project).map((change) => change.name),
    ...(project.waiting?.tools ?? []).flatMap((tool) =>
      tool.uses.map((use) => splitUse(use).connector),
    ),
  ];
  return [...new Set(names)];
}

function reachOf(actions: Action[], waiting: Action[], keyState: KeyState): Reach {
  if (waiting.length > 0) return actions.length > 0 ? "waiting" : "pending";
  if (actions.length === 0) return "off";
  return keyState === "live" ? "live" : "blocked";
}

/** Where a system is, and with which kind of key: as the version changes it, else as approved. */
function reachedAt(
  project: ProjectData,
  name: string,
): { host: string | null; credential: string | null } {
  const change = connectorChanges(project).find((each) => each.name === name);
  if (change) return { host: change.host, credential: change.credential };
  const granted = project.grants.find((grant) => grant.connector === name);
  return { host: granted?.host ?? null, credential: granted?.credential ?? null };
}

function systemOf(
  project: ProjectData,
  name: string,
  all: { approved: Action[]; waiting: Action[] },
): System {
  const key = project.connectors.find((connector) => connector.connector === name) ?? null;
  const keyState: KeyState = key?.state ?? "none";
  const actions = all.approved.filter((action) => action.endpoint.connector === name);
  const waiting = all.waiting.filter((action) => action.endpoint.connector === name);
  return {
    name,
    ...reachedAt(project, name),
    key,
    keyState,
    actions,
    waiting,
    reach: reachOf(actions, waiting, keyState),
  };
}

/** Each external system the project's AI reaches, or asks to. */
export function systemsOf(project: ProjectData): System[] {
  const all = { approved: approvedActions(project), waiting: waitingActions(project) };
  return systemNames(project).map((name) => systemOf(project, name, all));
}

/** What needs a project admin now: the version that waits, then each approved system without a key. */
export function needsOf(project: ProjectData, systems: System[]): Need[] {
  const needs: Need[] = [];
  const waiting = project.waiting;
  if (waiting && waiting.changes.length > 0) {
    const asked = systems
      .filter((system) => system.waiting.length > 0)
      .map((system) => system.name);
    needs.push({
      kind: "review",
      version: waiting.version,
      changes: waiting.changes.length,
      systems: asked,
    });
  }
  for (const system of systems) {
    if (system.actions.length > 0 && system.keyState !== "live") {
      needs.push({ kind: "key", system: system.name, revoked: system.keyState === "revoked" });
    }
  }
  return needs;
}

/** Which of the overview's moments the project is in. */
export function momentOf(project: ProjectData, needs: Need[]): Moment {
  if (project.waiting === null) return "empty";
  const approvedBefore =
    project.grants.length > 0 || project.versions.some((version) => version.approved_by !== null);
  if (!approvedBefore && needs.length > 0) return "first";
  return needs.length > 0 ? "needs" : "normal";
}

/** A system's key, as a key of its own. */
export function systemKey(system: System): Keyed {
  return {
    target: { purpose: "connector", name: system.name },
    words: credentialWords(system.credential),
    state: system.keyState,
    id: system.key?.credential_id ?? null,
    enteredBy: system.key?.entered_by ?? null,
    enteredAt: system.key?.entered_at ?? null,
  };
}

const MODEL_KEY_STATES: Record<ModelProviderKey["key"], KeyState> = {
  entered: "live",
  revoked: "revoked",
  needed: "none",
};

/**
 * Each model provider the newest version declares, with its own key: one per declared provider,
 * so two providers of one kind hold two keys, and a provider may share a connector's name.
 */
export function modelKeysOf(project: ProjectData): ModelKeyed[] {
  return project.models.map((provider) => ({
    target: { purpose: "model", name: provider.name, kind: provider.kind },
    words: MODEL_KEY_WORDS,
    state: MODEL_KEY_STATES[provider.key],
    id: provider.credential_id,
    enteredBy: provider.entered_by,
    enteredAt: provider.entered_at,
  }));
}
