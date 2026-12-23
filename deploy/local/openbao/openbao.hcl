# OpenBao as the local run's key service: a real server, never in development mode, keeping its
# data in pebbledb on the `openbao-data` volume. It listens only on its own Compose network, where
# `vault` and `openbao-init` reach it over TLS 1.3 alone, with the certificate the installation's
# authority made for its name; no host port is published.

storage "pebbledb" {
  path = "/openbao/file"
}

listener "tcp" {
  address         = "0.0.0.0:8200"
  tls_cert_file   = "/run/secrets/openbao-tls-cert"
  tls_key_file    = "/run/secrets/openbao-tls-key"
  tls_min_version = "tls13"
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
