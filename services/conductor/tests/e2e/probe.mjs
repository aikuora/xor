// What a wall test tries where an attacker stands, run there by Node, as `node --input-type=module -
// <checks>` reading this file on its standard input: each check of its JSON argument, `{ca, checks}`,
// answered as a short text of what it met, printed as one JSON array in the same order. A check is
// a plain HTTP request, a TLS handshake, an HTTPS request, a TCP connection, a name's lookup, a
// file's read, open or listing, or the processes there, each with its user and command line.
import { lookup } from "node:dns/promises";
import { closeSync, openSync, readFileSync, readdirSync } from "node:fs";
import { request } from "node:https";
import { connect as connectTcp } from "node:net";
import { connect as connectTls } from "node:tls";

/** How long a connection may take to answer before it counts as refused. */
const WAIT_MS = 5_000;

const { ca, checks } = JSON.parse(process.argv[2] ?? "{}");

/** The installation's authority, when the checks name its file. */
function authority() {
  return ca === undefined ? undefined : readFileSync(ca, "utf8");
}

/** What `start` met, once it calls back, or a refusal past `WAIT_MS`. */
function settled(start) {
  return new Promise((resolve) => {
    const timer = setTimeout(() => resolve("refused: no answer in time"), WAIT_MS);
    start((met) => {
      clearTimeout(timer);
      resolve(met);
    });
  });
}

/** A plain HTTP request: its status line and its body's first line when an HTTP answer came, a
 * refusal otherwise. */
function plain({ host, port }) {
  return settled((done) => {
    let read = "";
    const socket = connectTcp({ host, port });
    // Written without closing its side, which a server may take for a client gone before it
    // answers; the server closes once it answered, as the request asks.
    socket.on("connect", () => {
      socket.write(`GET / HTTP/1.1\r\nHost: ${host}\r\nConnection: close\r\n\r\n`);
    });
    socket.on("data", (chunk) => {
      read += chunk.toString("latin1");
    });
    socket.on("error", (error) => done(`refused: ${error.code}`));
    socket.on("close", () => {
      if (!read.startsWith("HTTP/")) return done("refused: no HTTP");
      const [head = "", body = ""] = read.split("\r\n\r\n");
      done(`answered ${head.split("\r\n")[0]}: ${body.split("\n")[0]}`);
    });
  });
}

/** A TLS handshake of `version`, as `name`, trusting the authority or, when not `trusted`, only
 * Node's public roots: the protocol agreed and whether the server was verified, or a refusal. */
function handshake({ host, port, name = host, trusted = true, version = "TLSv1.3" }) {
  return settled((done) => {
    const options = { host, port, servername: name, minVersion: version, maxVersion: version };
    const socket = connectTls(trusted ? { ...options, ca: authority() } : options);
    socket.on("secureConnect", () => {
      done(`${socket.getProtocol()} ${socket.authorized ? "verified" : "unverified"}`);
      socket.end();
    });
    socket.on("error", (error) => done(`refused: ${error.code}`));
  });
}

/** An HTTPS `GET` of `path`, trusting only the authority: the status answered, or a refusal. */
function fetched({ host, port, path }) {
  return settled((done) => {
    const asked = request({ host, port, path, ca: authority() }, (answer) => {
      answer.resume();
      done(`answered ${answer.statusCode}`);
    });
    asked.on("error", (error) => done(`refused: ${error.code}`));
    asked.end();
  });
}

/** A TCP connection alone. */
function reached({ host, port }) {
  return settled((done) => {
    const socket = connectTcp({ host, port });
    socket.on("connect", () => {
      done("connected");
      socket.destroy();
    });
    socket.on("error", (error) => done(`unreachable: ${error.code}`));
  });
}

async function named({ host }) {
  try {
    await lookup(host);
    return "resolved";
  } catch (error) {
    return `unresolved: ${error.code}`;
  }
}

/** A file's read, open or listing as this process's user may do it. */
function touched(act) {
  try {
    return act();
  } catch (error) {
    return `refused: ${error.code}`;
  }
}

/** Every process there, with the user it runs as and its command line. */
function processes() {
  return readdirSync("/proc")
    .filter((entry) => /^\d+$/.test(entry))
    .flatMap((pid) => {
      try {
        const status = readFileSync(`/proc/${pid}/status`, "utf8");
        const uid = Number(/^Uid:\s+(\d+)/m.exec(status)?.[1]);
        const command = readFileSync(`/proc/${pid}/cmdline`, "utf8").replaceAll("\0", " ").trim();
        return [{ pid: Number(pid), uid, command }];
      } catch {
        return [];
      }
    });
}

const tries = {
  plain,
  handshake,
  fetched,
  reached,
  named,
  read: ({ path }) => touched(() => `read ${readFileSync(path).length} bytes`),
  opened: ({ path }) => touched(() => (closeSync(openSync(path, "r")), "opened")),
  listed: ({ path }) => touched(() => `listed ${readdirSync(path).length}`),
  processes,
};

const met = [];
for (const check of checks ?? []) met.push(await tries[check.try](check));
console.log(JSON.stringify(met));
