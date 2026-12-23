// The walls between the local stack's units, tried from where an attacker stands, with
// `probe.mjs`: a container of its own on each internal network, beside the units, which tries
// their listeners and PostgreSQL without TLS 1.3 and the installation's authority; `sandbox`'s
// container as a user no project has, which a project's process shares its network with; and that
// container as a project's own user and as another's, against each other's process, folders and
// `sandbox`'s main process and key.
import { expect } from "vite-plus/test";

import type { Check, Stack } from "../../../../services/conductor/tests/e2e/stack.ts";

/** Each TLS listener of a unit or a store, by the network its peers reach it on. */
const LISTENERS = [
  { network: "units", host: "conductor", port: 8081 },
  { network: "units", host: "egress", port: 8080 },
  { network: "units", host: "vault", port: 8080 },
  { network: "openbao", host: "openbao", port: 8200 },
];
/** A user no project's process has: `sandbox` counts them up from 100000 at each start. */
const NO_PROJECT = "199999:199999";
/** Where `sandbox` keeps each project's compiled components and its processes' homes. */
const KEPT = "/var/lib/xor/compiled";
const HOMES = "/var/lib/xor/homes";
/** `sandbox`'s key to `conductor`, which only its main process reads. */
const SANDBOX_KEY = "/var/lib/xor/keys/sandbox-key";
/** What a refused try met. */
const REFUSED = expect.stringMatching(/^(refused|unreachable|unresolved)/);
/** A plain request to a TLS listener: refused, or, from OpenBao's Go listener, the one answer it
 * gives a plain request, which reaches nothing behind it. */
const PLAIN_REFUSED = expect.stringMatching(
  /^(refused|answered HTTP\/1\.0 400 Bad Request: Client sent an HTTP request to an HTTPS server\.$)/,
);
const DENIED = "refused: EACCES";

/** A process in `sandbox`'s container. */
interface Process {
  pid: number;
  uid: number;
  command: string;
}

/** Credentials attack 16 on each listener: from a container of its own on the listener's network,
 * a plain request, TLS 1.2, and a handshake trusting Node's public roots alone or naming another
 * server each get nothing; only TLS 1.3, verified with the installation's authority for the
 * listener's own name, connects. PostgreSQL lets no one in without TLS, nor with TLS 1.2, and
 * verified with the authority for its name, it asks for the role's password. */
export async function onlyTls(stack: Stack): Promise<void> {
  for (const { network, host, port } of LISTENERS) {
    const other = host === "vault" ? "egress" : "vault";
    const tries: Check[] = [
      { try: "plain", host, port },
      { try: "handshake", host, port, version: "TLSv1.2" },
      { try: "handshake", host, port, trusted: false },
      { try: "handshake", host, port, name: other },
      { try: "handshake", host, port },
    ];
    const met = await stack.probeOn(network, tries);
    expect(met, host).toEqual([PLAIN_REFUSED, REFUSED, REFUSED, REFUSED, "TLSv1.3 verified"]);
  }
  const at = "host=postgres dbname=postgres user=xor_conductor connect_timeout=5";
  expect(await stack.psqlOn(`${at} sslmode=disable`)).toMatch(/^refused: .*no encryption/s);
  const old = `${at} sslmode=require ssl_max_protocol_version=TLSv1.2`;
  expect(await stack.psqlOn(old)).toMatch(/^refused: .*(SSL|protocol version)/is);
  const verified = `${at} sslmode=verify-full sslrootcert=/ca.pem`;
  expect(await stack.psqlOn(verified)).toMatch(/^refused: .*no password supplied/s);
}

/** Code isolation attack 2, in part, from `sandbox`'s network as a user no project has: neither
 * PostgreSQL, `vault`, OpenBao nor the internet answers, by name or by address; `conductor`'s
 * internal listener answers a request without a key `401`, and its platform listener answers, as
 * it does anyone. */
export async function sandboxWalled(stack: Stack): Promise<void> {
  const stores = [
    { host: await stack.address("postgres", "database"), port: 5432 },
    { host: await stack.address("vault", "units"), port: 8080 },
    { host: await stack.address("openbao", "openbao"), port: 8200 },
    { host: "1.1.1.1", port: 443 },
  ];
  const tries: Check[] = [
    ...["postgres", "vault", "openbao"].map((host): Check => ({ try: "named", host })),
    ...stores.map(({ host, port }): Check => ({ try: "reached", host, port })),
    { try: "fetched", host: "conductor", port: 8081, path: "/internal/v1/work/projects" },
    { try: "plain", host: "conductor", port: 8080 },
  ];
  const met = await stack.probeInSandbox(NO_PROJECT, tries);
  expect(met.slice(0, 7)).toEqual(Array.from({ length: 7 }, () => REFUSED));
  expect(met.slice(7)).toEqual(["answered 401", expect.stringMatching(/^answered HTTP\/1\.1 /)]);
}

/** Code isolation attacks 4 and 13, in part, in `sandbox`'s container while `project`'s process
 * runs: a user no project has reads none of that process's environment, memory, kept components
 * or home; and that process's own user, which reads its own, reads none of the main process's
 * environment or memory, nor `sandbox`'s key. */
export async function processesWalled(stack: Stack, project: string): Promise<void> {
  const [listed] = await stack.probeInSandbox("0:0", [{ try: "processes" }]);
  const processes = listed as Process[];
  const theirs = processes.find(({ command }) => command.endsWith(` project ${project}`));
  const main = processes.find(({ uid, command }) => uid === 0 && command === "sandbox");
  if (theirs === undefined || main === undefined) {
    throw new Error(`no process of ${project} beside the main one: ${JSON.stringify(processes)}`);
  }
  expect(theirs.uid).toBeGreaterThanOrEqual(100_000);
  const kept = `${KEPT}/${project}`;
  const home = `${HOMES}/${theirs.uid}`;
  const another = await stack.probeInSandbox(NO_PROJECT, [
    { try: "read", path: `/proc/${theirs.pid}/environ` },
    { try: "opened", path: `/proc/${theirs.pid}/mem` },
    { try: "listed", path: kept },
    { try: "listed", path: home },
  ]);
  expect(another).toEqual([DENIED, DENIED, DENIED, DENIED]);
  const own = `${theirs.uid}:${theirs.uid}`;
  const itself = await stack.probeInSandbox(own, [
    { try: "read", path: `/proc/${theirs.pid}/environ` },
    { try: "listed", path: kept },
    { try: "read", path: `/proc/${main.pid}/environ` },
    { try: "opened", path: `/proc/${main.pid}/mem` },
    { try: "read", path: SANDBOX_KEY },
  ]);
  expect(itself).toEqual([
    expect.stringMatching(/^read /),
    expect.stringMatching(/^listed /),
    DENIED,
    DENIED,
    DENIED,
  ]);
}
