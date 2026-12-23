// A provider's client secret sealed for `vault`, as `xor projects create` seals it: HPKE in base
// mode with the sealed format's suite, DHKEM(X25519, HKDF-SHA256), HKDF-SHA256 and AES-128-GCM, for
// the project's public key, with no additional data and, as `info`, the canonical JSON of what it
// is sealed for: the format, the issuer as its name, the project, the purpose `oidc-client` and the
// ticket, its keys in lexicographic order, which `JSON.stringify` keeps as written.
import { AEAD_AES_128_GCM, CipherSuite, KDF_HKDF_SHA256, KEM_DHKEM_X25519_HKDF_SHA256 } from "hpke";

import type { ClientSecretSealed, Sealing } from "./generated/operation.ts";

const FORMAT = 1;
const PURPOSE = "oidc-client";

/** `secret`, the client secret of `issuer` for `project`, sealed with the key and ticket `sealing`
 * answered. */
export async function sealed(
  secret: string,
  { project, issuer }: { project: string; issuer: string },
  sealing: Sealing,
): Promise<ClientSecretSealed> {
  const suite = new CipherSuite(KEM_DHKEM_X25519_HKDF_SHA256, KDF_HKDF_SHA256, AEAD_AES_128_GCM);
  const key = await suite.DeserializePublicKey(Buffer.from(sealing.public_key, "base64url"));
  const what = { format: FORMAT, name: issuer, project, purpose: PURPOSE, ticket: sealing.ticket };
  const info = new TextEncoder().encode(JSON.stringify(what));
  const { encapsulatedSecret, ciphertext } = await suite.Seal(key, Buffer.from(secret), { info });
  return {
    format: FORMAT,
    key: sealing.key,
    ticket: sealing.ticket,
    enc: Buffer.from(encapsulatedSecret).toString("base64url"),
    ciphertext: Buffer.from(ciphertext).toString("base64url"),
  };
}
