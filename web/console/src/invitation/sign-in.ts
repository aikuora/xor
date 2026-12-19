// Starting a sign-in at one of the project's providers, redeeming an invitation or not: the
// platform answers with the provider's address, and the browser goes there.
import { failure } from "../api/answers.ts";
import { listProviders, startSignIn } from "../api/generated/platform.ts";

export async function providersOf(project: string): Promise<string[]> {
  const answer = await listProviders(project);
  if (answer.status !== 200) throw failure(answer);
  return answer.data.issuers;
}

export async function signIn(project: string, issuer: string, invitation?: string): Promise<void> {
  const answer = await startSignIn(project, { issuer, invitation: invitation ?? null });
  if (answer.status !== 200) throw failure(answer);
  window.location.assign(answer.data.authorization_url);
}
