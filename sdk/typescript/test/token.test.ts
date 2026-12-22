// The platform token against a stand-in platform: the exchange and the revocation as RFC 8693 and
// RFC 7009 put them, form-encoded and sent as the app with HTTP Basic, their refusals, and the
// session client asking its token source before each call, the stream's reconnections included.

import { readdirSync, readFileSync } from "node:fs";
import type { IncomingMessage } from "node:http";
import { fileURLToPath } from "node:url";

import { afterEach, describe, expect, test } from "vite-plus/test";

import { TokenRefused, UnexpectedAnswer, exchange, revoke } from "../src/client/index.ts";
import {
  PROJECT,
  SESSION,
  SESSIONS,
  closePlatforms,
  connect,
  first,
  json,
  kept,
  platform,
  shown,
  streaming,
} from "./platform.ts";

const TOKEN_ROUTE = `/v1/projects/${PROJECT}/token`;
const ID_TOKEN = "eyJ.id-token-for-the-app.sig";
/** An app whose id and secret both hold characters form-encoding changes. */
const APP = { clientId: "notes web:1", secret: "s3cr+t/=: é" };
const GRANTED = {
  access_token: "eyJ.platform.sig",
  issued_token_type: "urn:ietf:params:oauth:token-type:access_token",
  token_type: "Bearer",
  expires_in: 900,
};

afterEach(closePlatforms);

/** What a token route was asked: its path, its form's fields, and the app's Basic pair decoded. */
interface Asked {
  url: string | undefined;
  type: string | undefined;
  form: Record<string, string>;
  app: { clientId: string; secret: string } | undefined;
}

/** A form-encoded half of Basic, decoded as RFC 6749, section 2.3.1, has it encoded. */
function formDecoded(text: string): string {
  return decodeURIComponent(text.replaceAll("+", " "));
}

function asked(request: IncomingMessage, body: string): Asked {
  const authorization = request.headers.authorization ?? "";
  const pair = authorization.startsWith("Basic ")
    ? Buffer.from(authorization.slice("Basic ".length), "base64").toString()
    : undefined;
  const at = pair?.indexOf(":") ?? -1;
  return {
    url: request.url,
    type: request.headers["content-type"]?.split(";")[0],
    form: Object.fromEntries(new URLSearchParams(body)),
    app:
      pair === undefined || at < 0
        ? undefined
        : { clientId: formDecoded(pair.slice(0, at)), secret: formDecoded(pair.slice(at + 1)) },
  };
}

describe("exchange", () => {
  test("trades the ID token as RFC 8693 puts it, as the app, for a platform token", async () => {
    const seen: Asked[] = [];
    const address = await platform((request, response, body) => {
      seen.push(asked(request, body));
      json(response, 200, GRANTED);
    });
    const before = Date.now();
    const traded = await exchange({
      platform: address,
      project: PROJECT,
      idToken: ID_TOKEN,
      app: APP,
    });
    const after = Date.now();
    expect(traded.token).toBe(GRANTED.access_token);
    expect(traded.expiresAt.getTime()).toBeGreaterThanOrEqual(before + 900_000);
    expect(traded.expiresAt.getTime()).toBeLessThanOrEqual(after + 900_000);
    expect(seen).toEqual([
      {
        url: TOKEN_ROUTE,
        type: "application/x-www-form-urlencoded",
        form: {
          grant_type: "urn:ietf:params:oauth:grant-type:token-exchange",
          subject_token: ID_TOKEN,
          subject_token_type: "urn:ietf:params:oauth:token-type:id_token",
        },
        app: APP,
      },
    ]);
  });

  test.each([
    [400, "invalid_request"],
    [400, "unsupported_grant_type"],
    [400, "invalid_grant"],
    [401, "invalid_client"],
    [502, "temporarily_unavailable"],
  ] as const)("a %i %s is a TokenRefused with its code", async (status, error) => {
    const address = await platform((_, response) => json(response, status, { error }));
    const refusal = exchange({ platform: address, project: PROJECT, idToken: ID_TOKEN, app: APP });
    await expect(refusal).rejects.toBeInstanceOf(TokenRefused);
    await expect(refusal).rejects.toMatchObject({ status, error, message: error });
  });

  test.each([
    ["no token", { ...GRANTED, access_token: undefined }],
    ["an empty token", { ...GRANTED, access_token: "" }],
    [
      "another kind of token",
      { ...GRANTED, issued_token_type: "urn:ietf:params:oauth:token-type:id_token" },
    ],
    ["another type of token", { ...GRANTED, token_type: "DPoP" }],
    ["no lifetime", { ...GRANTED, expires_in: undefined }],
    ["a lifetime that is not whole seconds", { ...GRANTED, expires_in: 1.5 }],
    ["no time left", { ...GRANTED, expires_in: 0 }],
  ])("an answer with %s is an UnexpectedAnswer", async (_, answer) => {
    const address = await platform((_request, response) => json(response, 200, answer));
    const traded = exchange({ platform: address, project: PROJECT, idToken: ID_TOKEN, app: APP });
    await expect(traded).rejects.toBeInstanceOf(UnexpectedAnswer);
  });

  test("refuses a project id that is not a UUID before anything is sent", async () => {
    const options = {
      platform: "http://127.0.0.1:1",
      project: "../x",
      idToken: ID_TOKEN,
      app: APP,
    };
    await expect(exchange(options)).rejects.toBeInstanceOf(TypeError);
  });
});

describe("revoke", () => {
  test("sends the platform token as RFC 7009 puts it, as the app, with no bearer", async () => {
    const seen: Asked[] = [];
    const address = await platform((request, response, body) => {
      seen.push(asked(request, body));
      json(response, 200, {});
    });
    await revoke({ platform: address, project: PROJECT, token: GRANTED.access_token, app: APP });
    expect(seen).toEqual([
      {
        url: `${TOKEN_ROUTE}/revoke`,
        type: "application/x-www-form-urlencoded",
        form: { token: GRANTED.access_token },
        app: APP,
      },
    ]);
  });

  test("a 401 invalid_client is a TokenRefused", async () => {
    const address = await platform((_, response) =>
      json(response, 401, { error: "invalid_client" }),
    );
    const refusal = revoke({ platform: address, project: PROJECT, token: "t", app: APP });
    await expect(refusal).rejects.toMatchObject({ status: 401, error: "invalid_client" });
  });
});

describe("the client's token", () => {
  test("is asked for before each call and carried on each, as a bearer", async () => {
    const carried: string[] = [];
    const address = await platform((request, response) => {
      carried.push(`${request.method} ${request.headers.authorization}`);
      if (request.url === SESSIONS) {
        json(response, 201, { id: SESSION });
      } else if (request.method === "POST") {
        json(response, 202, { seq: 1 });
      } else {
        streaming(response);
        response.write(kept(1, { type: "message", id: SESSION, text: "Hi." }));
      }
    });
    let asked = 0;
    const app = connect(address, () => `token-${++asked}`);
    await app.sessions.open("assistant");
    await app.send(SESSION, "Hi.");
    await first(app.stream(SESSION), 1);
    expect(carried).toEqual(["POST Bearer token-1", "POST Bearer token-2", "GET Bearer token-3"]);
  });

  test("is asked for again when the stream connects again, which carries the fresh one", async () => {
    const carried: string[] = [];
    const address = await platform((request, response) => {
      carried.push(`${request.headers["last-event-id"]} ${request.headers.authorization}`);
      streaming(response);
      if (request.headers["last-event-id"] === "0") {
        // The platform ends a stream once the token it opened with expires.
        response.end(kept(1, { type: "message", id: SESSION, text: "Hi." }));
      } else {
        response.write(kept(2, { type: "answer", text: "Hello.", finish: "stop" }));
      }
    });
    const tokens = ["expiring", "fresh"];
    const app = connect(address, async () => tokens.shift() ?? "none left");
    expect(shown(await first(app.stream(SESSION), 2))).toEqual(["1 message", "2 answer"]);
    expect(carried).toEqual(["0 Bearer expiring", "1 Bearer fresh"]);
  });

  test("that cannot be had when the stream connects again ends the stream with its failure", async () => {
    let requests = 0;
    const address = await platform((_, response) => {
      requests += 1;
      streaming(response);
      // The platform ends a stream once the token it opened with expires.
      response.end(kept(1, { type: "message", id: SESSION, text: "Hi." }));
    });
    const failure = new Error("the provider's token could not be refreshed");
    let asked = 0;
    const app = connect(address, async () => {
      asked += 1;
      return asked === 1 ? "expiring" : Promise.reject(failure);
    });
    await expect(first(app.stream(SESSION), 2)).rejects.toBe(failure);
    expect([requests, asked]).toEqual([1, 2]);
  });

  test("that cannot be had fails the call, and nothing is sent", async () => {
    let requests = 0;
    const address = await platform((_, response) => {
      requests += 1;
      json(response, 201, { id: SESSION });
    });
    const failure = new Error("the provider's token could not be refreshed");
    const app = connect(address, () => Promise.reject(failure));
    await expect(app.sessions.open("assistant")).rejects.toBe(failure);
    expect(requests).toBe(0);
  });
});

test("the client writes nothing to the console, so no token reaches a log", () => {
  const folder = fileURLToPath(new URL("../src/client/", import.meta.url));
  for (const file of readdirSync(folder)) {
    expect(readFileSync(`${folder}${file}`, "utf8"), file).not.toMatch(/\bconsole\./);
  }
});
