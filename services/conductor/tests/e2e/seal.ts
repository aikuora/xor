// A secret sealed for `vault`, as `xor projects create` seals a provider's client secret and a
// governance client seals a credential a project admin enters: HPKE in base mode with the sealed
// format's suite, DHKEM(X25519, HKDF-SHA256), HKDF-SHA256 and AES-128-GCM, for the project's
// public key, with no additional data and, as `info`, the canonical JSON of what it is sealed for:
// the format, a model key's kind, the name it is entered under (the connector, the model provider
// or the issuer), the project, the purpose (`connector`, `model` or `oidc-client`) and the ticket,
// its keys in lexicographic order, which `JSON.stringify` keeps as written. A model key's sealed
// credential names its kind too.
import { AEAD_AES_128_GCM, CipherSuite, KDF_HKDF_SHA256, KEM_DHKEM_X25519_HKDF_SHA256 } from "hpke";

import type { ClientSecretSealed, ClientSecretSealedKind } from "./generated/operation.ts";

const FORMAT = 1;

/** What a secret is sealed for. */
export interface Purpose {
  readonly project: string;
  readonly purpose: "connector" | "model" | "oidc-client";
  readonly name: string;
  /** A model key's kind; nothing else names one. */
  readonly kind?: ClientSecretSealedKind;
}

/** The project's key and the ticket a sealing names, as the platform answered them. */
export interface Sealing {
  readonly key: string | null;
  readonly public_key: string | null;
  readonly ticket: string | null;
}

/** `secret` sealed for `what`, with the key and ticket `sealing` answered. */
export async function sealed(
  secret: string,
  what: Purpose,
  sealing: Sealing,
): Promise<ClientSecretSealed> {
  const { key: id, public_key: publicKey, ticket } = sealing;
  if (id === null || publicKey === null || ticket === null) {
    throw new Error("the platform answered no key to seal for");
  }
  const suite = new CipherSuite(KEM_DHKEM_X25519_HKDF_SHA256, KDF_HKDF_SHA256, AEAD_AES_128_GCM);
  const key = await suite.DeserializePublicKey(Buffer.from(publicKey, "base64url"));
  const kind = what.kind === undefined ? {} : { kind: what.kind };
  const info = new TextEncoder().encode(
    JSON.stringify({
      format: FORMAT,
      ...kind,
      name: what.name,
      project: what.project,
      purpose: what.purpose,
      ticket,
    }),
  );
  const { encapsulatedSecret, ciphertext } = await suite.Seal(key, Buffer.from(secret), { info });
  return {
    format: FORMAT,
    key: id,
    ticket,
    ...kind,
    enc: Buffer.from(encapsulatedSecret).toString("base64url"),
    ciphertext: Buffer.from(ciphertext).toString("base64url"),
  };
}
