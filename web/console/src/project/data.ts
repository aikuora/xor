// Everything a section of the console draws, read from the platform API at once: the session's
// person and project, the version that waits with its changes, the Grants, each connector's
// credential, each declared model provider's key and the project's versions.
import { NOT_ADMIN, SIGNED_OUT, failure } from "../api/answers.ts";
import {
  listConnectorCredentials,
  listGrants,
  listModelProviders,
  listVersions,
  readSession,
  readWaitingChanges,
} from "../api/generated/platform.ts";
import type {
  ConnectorCredential,
  DeployedVersion,
  Grant,
  ModelProviderKey,
  WaitingChanges,
} from "../api/generated/platform.ts";

/** The session's person, as their provider vouched for them. */
export interface Person {
  id: string;
  issuer: string;
  subject: string;
  expiresAt: string;
}

export interface ProjectData {
  id: string;
  name: string;
  person: Person;
  /** The newest version and what of it waits; `null` while no version runs. */
  waiting: WaitingChanges | null;
  grants: Grant[];
  connectors: ConnectorCredential[];
  /** Each model provider the newest version declares, with where its key stands. */
  models: ModelProviderKey[];
  versions: DeployedVersion[];
  /** When it was read: what "today" means on every page drawn from it. */
  readAt: Date;
}

export type Loaded =
  | { kind: "signed-out" }
  | { kind: "not-admin" }
  | { kind: "ready"; project: ProjectData };

/** The newest version that waits, or `null` when the project has none running. */
async function waitingOf(project: string): Promise<WaitingChanges | null> {
  const answer = await readWaitingChanges(project);
  if (answer.status === 200) return answer.data;
  if (answer.status === 404) return null;
  throw failure(answer);
}

async function grantsOf(project: string): Promise<Grant[]> {
  const answer = await listGrants(project);
  if (answer.status !== 200) throw failure(answer);
  return answer.data.grants;
}

async function connectorsOf(project: string): Promise<ConnectorCredential[]> {
  const answer = await listConnectorCredentials(project);
  if (answer.status !== 200) throw failure(answer);
  return answer.data.connectors;
}

async function modelsOf(project: string): Promise<ModelProviderKey[]> {
  const answer = await listModelProviders(project);
  if (answer.status !== 200) throw failure(answer);
  return answer.data.model_providers;
}

async function versionsOf(project: string): Promise<DeployedVersion[]> {
  const answer = await listVersions(project);
  if (answer.status !== 200) throw failure(answer);
  return answer.data.versions;
}

/** Reads the project `id` as its project admin; who is signed out or no admin reads nothing. */
export async function loadProject(id: string): Promise<Loaded> {
  const session = await readSession(id);
  if (session.status === SIGNED_OUT) return { kind: "signed-out" };
  if (session.status === NOT_ADMIN) return { kind: "not-admin" };
  if (session.status !== 200) throw failure(session);
  const [waiting, grants, connectors, models, versions] = await Promise.all([
    waitingOf(id),
    grantsOf(id),
    connectorsOf(id),
    modelsOf(id),
    versionsOf(id),
  ]);
  const { person_id, issuer, subject, expires_at, project_name } = session.data;
  const person = { id: person_id, issuer, subject, expiresAt: expires_at };
  return {
    kind: "ready",
    project: {
      id,
      name: project_name,
      person,
      waiting,
      grants,
      connectors,
      models,
      versions,
      readAt: new Date(),
    },
  };
}
