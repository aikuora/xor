# OpenBao as the local run's key service: a real server, never in development mode, keeping its
# data in pebbledb on the `openbao-data` volume. It listens without TLS only on the Compose
# network, where `vault` and `openbao-init` reach it; no host port is published.

storage "pebbledb" {
  path = "/openbao/file"
}

listener "tcp" {
  address     = "0.0.0.0:8200"
  tls_disable = "true"
}

# The container cannot lock memory without the IPC_LOCK capability; a local run's key service
# accepts that its memory may be swapped.
disable_mlock = true

# Every request and answer, with its secrets hashed, on the `openbao-audit` volume. OpenBao only
# accepts audit devices declared here, not enabled through its API.
audit "file" "file" {
  options {
    file_path = "/openbao/logs/audit.log"
  }
}
