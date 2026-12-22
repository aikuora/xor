// The apps of a project, read from the platform API when its apps' pages open, each time, so a page
// drawn after an act shows what the act changed.
import { failure } from "../api/answers.ts";
import { listApps } from "../api/generated/platform.ts";
import { issuersOf } from "./apps.ts";
import type { TrustedIssuer } from "./apps.ts";

export async function loadApps(project: string): Promise<TrustedIssuer[]> {
  const answer = await listApps(project);
  if (answer.status !== 200) throw failure(answer);
  return issuersOf(answer.data);
}
