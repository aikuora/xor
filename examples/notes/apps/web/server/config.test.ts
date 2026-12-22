// The server's settings, checked as it starts: it never starts sending a browser, or a person's ID
// token, over plain HTTP beyond this machine, nor without its secret at the provider.
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { afterAll, beforeAll, describe, expect, it } from "vite-plus/test";

import { ConfigError, configOf } from "./config.ts";

let folder = "";
let secretFile = "";

beforeAll(async () => {
  folder = await mkdtemp(join(tmpdir(), "notes-web-config-"));
  secretFile = join(folder, "client-secret");
  await writeFile(secretFile, "the client secret\n");
});

afterAll(() => rm(folder, { recursive: true, force: true }));

function settings(changed: Record<string, string | undefined> = {}) {
  return {
    NOTES_ADDRESS: "https://notes.acme.example",
    NOTES_PLATFORM: "https://xor.acme.example",
    NOTES_PROJECT: "0B0E7F4E-7C55-4C4E-9D55-6B1D2F0C9A01",
    NOTES_ISSUER: "https://accounts.acme.example",
    NOTES_PROVIDER: "Acme",
    NOTES_CLIENT_ID: "notes-web",
    NOTES_CLIENT_SECRET_FILE: secretFile,
    NOTES_APP_SECRET_FILE: join(folder, "app-secret"),
    ...changed,
  };
}

describe("the server's settings", () => {
  it("are read with the secret at the provider, and only the app secret's file named", () => {
    const config = configOf(settings());
    expect(config.clientSecret).toBe("the client secret");
    expect(config.appSecretFile).toBe(join(folder, "app-secret"));
    expect(config.project).toBe("0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01");
    expect(config.port).toBe(8080);
    expect(config.issuerBase.href).toBe("https://accounts.acme.example/");
  });

  it("take plain HTTP for a browser's addresses only on this machine", () => {
    const local = configOf(
      settings({
        NOTES_ADDRESS: "http://localhost:4100",
        NOTES_ISSUER: "http://127.0.0.1:5556/dex",
      }),
    );
    expect(local.address.href).toBe("http://localhost:4100/");
    for (const name of ["NOTES_ADDRESS", "NOTES_ISSUER"]) {
      expect(() => configOf(settings({ [name]: "http://notes.acme.example" }))).toThrow(
        ConfigError,
      );
    }
  });

  it("take plain HTTP for what only the server reaches, as on a private network", () => {
    const config = configOf(
      settings({ NOTES_PLATFORM: "http://conductor:8080", NOTES_ISSUER_BASE: "http://dex:5556" }),
    );
    expect(config.platform).toBe("http://conductor:8080");
    expect(config.issuerBase.href).toBe("http://dex:5556/");
  });

  it("refuse a setting missing or wrong, naming it", () => {
    const wrong: Record<string, string | undefined> = {
      NOTES_CLIENT_ID: undefined,
      NOTES_PROJECT: "notes",
      NOTES_PORT: "70000",
      NOTES_PLATFORM: "ftp://xor.acme.example",
      NOTES_CLIENT_SECRET_FILE: join(folder, "missing"),
    };
    for (const [name, value] of Object.entries(wrong)) {
      expect(() => configOf(settings({ [name]: value }))).toThrow(name);
    }
  });

  it("refuse a secret file that is empty", async () => {
    const empty = join(folder, "empty");
    await writeFile(empty, "\n");
    expect(() => configOf(settings({ NOTES_CLIENT_SECRET_FILE: empty }))).toThrow("empty file");
  });
});
