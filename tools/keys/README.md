# keys

Makes an installation's trust once: its authority, a certificate for each server's name that
authority signed, the Ed25519 key `conductor` signs its requests to the other units with, and the
engine's own Ed25519 key, which signs its client assertions at the team issuer. It is no unit and is never deployed: the root `Dockerfile` builds it as the target `keys`, in a cargo build
of its own that no unit's image copies, and the local run (`deploy/local/run.sh up`) runs it once per
Compose project, as this machine's user, into `target/local/<project>/keys/`, which Compose hands
the units as secrets.

## How it works

```mermaid
flowchart LR
  run["run.sh up"]
  keys["keys <folder>"]
  folder["the folder: ca.pem, a certificate and key per server, request keys, engine key"]
  units["the units, through Compose's secrets"]
  run -- "once per project" --> keys
  keys -- "writes, unless it holds ca.pem and engine-key" --> folder
  folder --> units
```

`keys <folder>` writes nothing when the folder already holds `ca.pem` and `engine-key`, so a
project keeps its set across starts; removing the folder makes a new one at the next start. A
folder that holds `ca.pem` alone, made before the engine had its own key, gets that key and
nothing else. Otherwise it makes the
authority, an ECDSA P-256 key that lives only in memory, so its private key is never written and,
once the servers' certificates are signed, it can sign no other, with a certificate valid for ten
years from today that may sign server certificates only. For each of `conductor`, `egress`,
`vault`, `postgres` and `openbao` it makes a new ECDSA P-256 key and a certificate for that one DNS
name, for server authentication, valid as long as the authority. It makes `conductor`'s request
key and the engine's own key, two Ed25519 keys, in the same PKCS#8 v1 form as the keys of platform
tokens, each public half before its private one. It writes the authority's certificate last, so a run stopped half-way leaves no `ca.pem` and the next one makes a
whole new set. Every file is readable by all on this machine (`0644`), since each unit's own user
reads it through a bind mount, in a folder only one Compose project uses:

| File | What it holds |
| --- | --- |
| `ca.pem` | The authority's certificate, in PEM: what every client of another unit trusts, alone |
| `<server>.pem` | The certificate of `<server>`, in PEM |
| `<server>.key` | Its private key, in PKCS#8 PEM |
| `request-keys` | `conductor`'s request key: one line, its private key in PKCS#8 v1, in base64, the form of `XOR_CONDUCTOR_TOKEN_KEYS_FILE` |
| `request-public-keys` | One line: its public key's `SubjectPublicKeyInfo` (RFC 8410), in base64 |
| `engine-key` | The engine's own key, apart from the token keys and never rotated with them: one line, its private key in PKCS#8 v1, in base64, the form of `XOR_CONDUCTOR_ENGINE_KEY_FILE` |
| `engine-public-key` | One line: its public key's `SubjectPublicKeyInfo` (RFC 8410), in base64, which the local run hands the test issuer |

The library gives the same pieces to tests, which make throwaway authorities and certificates as
an installation's are: `Authority::new`, `Authority::issue(name)` (an `Issued` certificate and key),
`Authority::pem`, `ed25519_key` and `write`.

## Contracts

None.
