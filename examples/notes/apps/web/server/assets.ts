// The built pages, read once at start: each file by its path, and `index.html` for every other
// page's address, since the pages' own router draws them. Each answer carries the policy that lets
// them run only these files, under Trusted Types.
import { readFileSync, readdirSync } from "node:fs";
import type { ServerResponse } from "node:http";
import { extname, join, relative, sep } from "node:path";

import { SECURITY_HEADERS } from "./http.ts";

const INDEX = "index.html";

/** Where the build writes the files whose names carry their content's hash, kept for a year. */
const HASHED = "/assets/";
const KEPT = "public, max-age=31536000, immutable";

/** The media type of each kind of file the build writes; any other is served as bytes. */
const MEDIA: Readonly<Record<string, string>> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".woff2": "font/woff2",
};
const BYTES = "application/octet-stream";

interface Asset {
  readonly bytes: Buffer;
  readonly media: string;
}

/** The built pages cannot be served. */
export class AssetsError extends Error {
  constructor(message: string, options?: ErrorOptions) {
    super(message, options);
    this.name = "AssetsError";
  }
}

function read(folder: string): Map<string, Asset> {
  const assets = new Map<string, Asset>();
  for (const entry of readdirSync(folder, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const path = join(entry.parentPath, entry.name);
    const name = `/${relative(folder, path).split(sep).join("/")}`;
    assets.set(name, { bytes: readFileSync(path), media: MEDIA[extname(path)] ?? BYTES });
  }
  return assets;
}

export class Assets {
  readonly #assets: Map<string, Asset>;
  readonly #index: Asset;

  /** The pages built into `folder`, which must hold `index.html`. */
  constructor(folder: string) {
    try {
      this.#assets = read(folder);
    } catch (error) {
      throw new AssetsError(`the built pages cannot be read in ${folder}`, { cause: error });
    }
    const index = this.#assets.get(`/${INDEX}`);
    if (index === undefined) throw new AssetsError(`${folder} holds no ${INDEX}: build the pages`);
    this.#index = index;
  }

  /** Answers the file at `path`, or the pages' `index.html` for any other address. */
  serve(path: string, response: ServerResponse): void {
    const found = this.#assets.get(path);
    const asset = found ?? this.#index;
    const cache = found !== undefined && path.startsWith(HASHED) ? KEPT : "no-cache";
    response.writeHead(200, {
      ...SECURITY_HEADERS,
      "content-type": asset.media,
      "cache-control": cache,
    });
    response.end(asset.bytes);
  }
}
