// Adding an app answers its secret once, which the page takes from the answer and keeps nowhere
// else; a client id the platform refuses comes back with why, as the form draws it on its field;
// any other answer is a failure with the platform's status.
import { afterEach, describe, expect, it, vi } from "vite-plus/test";

import { ApiFailure } from "../api/answers.ts";
import { PROJECT } from "../project/testing.ts";
import { addApp } from "./adding.ts";

const ACT = "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40";
const SECRET = "11111111-2222-4333-8444-555555555555";

function platform(status: number, answer: unknown) {
  const fetched = vi.fn(async (_url: string, _init: RequestInit) =>
    Response.json(answer, { status }),
  );
  vi.stubGlobal("fetch", fetched);
  return fetched;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("adding an app", () => {
  it("performs the act with nothing in it, and answers the secret the platform gave", async () => {
    const performed = { id: ACT, kind: "add_app", state: "performed", revocation_id: null };
    const fetched = platform(200, { ...performed, secret: SECRET });
    await expect(addApp(PROJECT, ACT)).resolves.toEqual({ secret: SECRET });
    expect(fetched.mock.calls[0]?.[0]).toBe(`/v1/projects/${PROJECT}/acts/${ACT}/perform`);
    expect(fetched.mock.calls[0]?.[1].body).toBe("{}");
  });

  it("is not done when the platform gives no secret", async () => {
    platform(200, { id: ACT, kind: "add_app", state: "performed", revocation_id: null });
    await expect(addApp(PROJECT, ACT)).rejects.toThrow("without its secret");
  });

  it("is refused as taken when another project lists the client id at that provider", async () => {
    const error = "a project lists that app at the issuer already";
    platform(409, { error, reason: "app_listed" });
    await expect(addApp(PROJECT, ACT)).resolves.toEqual({ refused: "taken" });
  });

  it("is refused as the platform's when it is the client console signs admins in with", async () => {
    const error =
      "that is the project's own platform client at the issuer, whose tokens are console's";
    platform(409, { error, reason: "platform_client" });
    await expect(addApp(PROJECT, ACT)).resolves.toEqual({ refused: "platform" });
  });

  it("fails as any act does on a refusal that names no reason, with its status", async () => {
    platform(409, { error: "the act was already performed" });
    const failed = await addApp(PROJECT, ACT).catch((error: unknown) => error);
    expect(failed).toBeInstanceOf(ApiFailure);
    expect(failed).toMatchObject({ status: 409 });
  });
});
