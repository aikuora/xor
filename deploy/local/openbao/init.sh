#!/bin/sh
# Prepares the local run's OpenBao at every start of the Compose project, then exits:
#
#   1. initializes it the first time, with a single unseal key share, and keeps that key and the
#      root token on the `openbao-unseal` volume, which only this container mounts;
#   2. unseals it, since OpenBao starts sealed after every restart;
#   3. enables the Transit engine with the master key `xor-master`, once;
#   4. writes the policy that lets vault only encrypt and decrypt with that key;
#   5. revokes vault's previous token and writes a fresh one, with no default policy, to the
#      `openbao-token` volume, which vault mounts read-only.
#
# It runs as root in OpenBao's own image, whose `bao` client reaches the server at BAO_ADDR over
# TLS, trusting only the installation's authority in BAO_CACERT.
set -eu

unseal=/openbao/unseal
token=/run/openbao/token

# Waits until the server answers: `bao status` exits 1 on an error, 2 when sealed.
until bao status >/dev/null 2>&1 || [ $? -eq 2 ]; do
  sleep 1
done

# `bao operator init -status` exits 0 when initialized and 2 when not.
if ! bao operator init -status >/dev/null 2>&1; then
  umask 077
  bao operator init -key-shares=1 -key-threshold=1 >"$unseal/init.txt"
  sed -n 's/^Unseal Key 1: //p' "$unseal/init.txt" >"$unseal/unseal-key"
  sed -n 's/^Initial Root Token: //p' "$unseal/init.txt" >"$unseal/root-token"
  rm "$unseal/init.txt"
fi

if ! bao status >/dev/null 2>&1; then
  bao operator unseal "$(cat "$unseal/unseal-key")" >/dev/null
fi

BAO_TOKEN=$(cat "$unseal/root-token")
export BAO_TOKEN

if ! bao secrets list | grep -q '^transit/'; then
  bao secrets enable transit >/dev/null
fi
# Creating the key again leaves the existing one as it is.
bao write -f transit/keys/xor-master >/dev/null

bao policy write xor-vault - >/dev/null <<'POLICY'
path "transit/encrypt/xor-master" {
  capabilities = ["update"]
}
path "transit/decrypt/xor-master" {
  capabilities = ["update"]
}
POLICY

if [ -s "$token" ]; then
  bao token revoke "$(cat "$token")" >/dev/null 2>&1 || true
fi
# An orphan token without a TTL, so vault keeps working while the project runs; the next start
# replaces it.
fresh=$(bao token create -orphan -no-default-policy -policy=xor-vault -field=token)
umask 022
printf '%s' "$fresh" >"$token.new"
chmod 0444 "$token.new"
mv "$token.new" "$token"
