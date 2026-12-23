# config

Reads a unit's settings from the environment into typed values at start, so a unit exits with an
error before it listens when one is missing or invalid. It serves flow 1, the governed write.

## How it works

```mermaid
flowchart LR
  unit["a unit's config: its settings and their checks"]
  config["config: required, optional, secret_file, file, internal_url, postgres_url, address, json, seconds"]
  environment["the process's environment"]
  unit -- "asks for each setting" --> config
  config -- "reads" --> environment
```

**config** owns nothing. `Settings` reads from the environment (`environment()`), or from any
lookup in a test. `required` refuses a setting that is not set, `optional` treats an empty one as
not set, `secret_file` reads a secret from the file a setting names, without its final line break,
and refuses an unreadable or empty file, `file` reads the path of a file that exists, such as a
certificate a unit reads once at start, `server_files` the paths of a server's certificate and
key (`ServerFiles`), `internal_url` reads another unit's base URL, which must be `https`, or `http`
only on the loopback, by `link`'s own rule, so an address is refused at start exactly when the unit's
client would refuse it, `postgres_url` refuses a URL of another scheme, or one that names a host
off the loopback without `sslmode=verify-full` and an `sslrootcert`, so a unit reaches its database
only over TLS, verifying the server's certificate for its name against the authority that file
holds, `address` reads an address and
port with a default, `json` reads JSON of a given type, and `seconds` reads a duration written as
whole seconds, minutes, hours or days (`90s`, `30m`, `12h`, `30d`), leaving its bounds to the unit; each error
names the setting and what it must be. `every_interface(port)` is the default address a unit listens on in its container.
Interface: `Settings`, `SettingError`, `ServerFiles`, `environment`, `every_interface`,
`invalid`.

## Contracts

None.

## Use cases

```mermaid
sequenceDiagram
  participant M as a unit's main
  participant C as its Config::read
  participant S as Settings
  M->>C: environment()
  C->>S: required, address or json, per setting
  S-->>C: the value, or the error that names it
  C-->>M: the configuration, or exit before listening
```
