// Sealing a connector's credential or a model provider's key in this browser, so only `vault`
// opens it: HPKE in base mode with the sealed format's suite, DHKEM(X25519, HKDF-SHA256),
// HKDF-SHA256 and AES-128-GCM, for the project's public key, with the `info` of the project, what
// the key is for and the act's ticket and no additional data. The `hpke` library does the
// cryptography; this is the one place that calls it.
import { AEAD_AES_128_GCM, CipherSuite, KDF_HKDF_SHA256, KEM_DHKEM_X25519_HKDF_SHA256 } from "hpke";

import type { ProviderKind } from "../api/generated/platform.ts";
import { fromBase64Url, toBase64Url } from "./base64url.ts";
import { SEALED_FORMAT, sealedInfo } from "./info.ts";
import type { KeyTarget } from "./info.ts";

export const SUITE = new CipherSuite(
  KEM_DHKEM_X25519_HKDF_SHA256,
  KDF_HKDF_SHA256,
  AEAD_AES_128_GCM,
);

/**
 * What a key is sealed for: the project, what the key is for, and what the entry act answered,
 * the project's key and its id, and the act's ticket.
 */
export interface SealingFor {
  project: string;
  target: KeyTarget;
  key: string;
  publicKey: string;
  ticket: string;
}

/** A sealed credential, in the published format; a model key also names its provider's kind. */
export interface Sealed {
  format: typeof SEALED_FORMAT;
  key: string;
  ticket: string;
  kind?: ProviderKind;
  enc: string;
  ciphertext: string;
}

/**
 * Seals `credential` for `sealing`. The bytes of the credential are overwritten once sealed; the
 * string itself is the caller's, who drops it.
 */
export async function sealCredential(credential: string, sealing: SealingFor): Promise<Sealed> {
  const publicKey = await SUITE.DeserializePublicKey(fromBase64Url(sealing.publicKey));
  const plaintext = new TextEncoder().encode(credential);
  try {
    const { target } = sealing;
    const info = sealedInfo(sealing.project, target, sealing.ticket);
    const { encapsulatedSecret, ciphertext } = await SUITE.Seal(publicKey, plaintext, { info });
    return {
      format: SEALED_FORMAT,
      key: sealing.key,
      ticket: sealing.ticket,
      ...(target.purpose === "model" ? { kind: target.kind } : {}),
      enc: toBase64Url(encapsulatedSecret),
      ciphertext: toBase64Url(ciphertext),
    };
  } finally {
    plaintext.fill(0);
  }
}
