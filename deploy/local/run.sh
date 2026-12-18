#!/bin/sh
# The governed chain on this machine, in Docker: the platform's compose.yaml with the end-to-end
# fixture's overlay, under a Compose project named after this worktree.
#
#   run.sh up       builds the tool, then builds and starts everything, and prints the operator's
#                   credential the first time
#   run.sh ports    prints `platform=<port>`, `notes=<port>` and `postgres=<port>`
#   run.sh down     stops and removes everything, volumes included
#
# The project is `xor-<cksum of the worktree's path>`, or XOR_LOCAL_PROJECT when set, and Docker
# picks every published host port, so two worktrees never share a project or a port. Each project
# has its own service keys, in target/local/<project>/, removed with it.
set -eu
cd "$(dirname "$0")/../.."
root=$(pwd)
project=${XOR_LOCAL_PROJECT:-xor-$(printf '%s' "$root" | cksum | cut -d' ' -f1)}
state=target/local
e2e=services/conductor/tests/e2e
e2e_project=0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01

secrets=$state/$project

compose() {
  XOR_NOTES_KEY=$(cat "$state/notes-key" 2>/dev/null || true) XOR_SECRETS_DIR="$root/$secrets" \
    docker compose -p "$project" -f compose.yaml -f "$e2e/compose.yaml" "$@"
}

# The notes API's key, made once per worktree; only vault and the notes API receive it.
notes_key() {
  mkdir -p "$state"
  if [ ! -s "$state/notes-key" ]; then
    od -An -N24 -tx1 /dev/urandom | tr -d ' \n' >"$state/notes-key"
  fi
}

# conductor's and egress's service keys, made once per Compose project. The containers' users
# read them through Compose's secrets, which are bind mounts, so they are readable by all on
# this machine, in a folder only this project uses.
service_keys() {
  mkdir -p "$secrets"
  for caller in conductor egress; do
    if [ ! -s "$secrets/$caller-key" ]; then
      od -An -N32 -tx1 /dev/urandom | tr -d ' \n' >"$secrets/$caller-key"
      chmod 0644 "$secrets/$caller-key"
    fi
  done
}

# The end-to-end project's component, named after the project: the SDK, the project's bundle with
# the SDK's build, then a component.
build_tool() {
  pnpm --filter @aikuora/xor --silent run build >/dev/null
  (cd "$e2e/add-note" && pnpm exec vite build --logLevel warn)
  mkdir -p target/e2e/tools
  pnpm exec componentize-js "$e2e/add-note/.xor/build/project.js" -w contracts/external/tool.wit \
    -n project -d stdio random clocks http fetch-event -o "target/e2e/tools/$e2e_project.wasm" >/dev/null
}

# Removes unused Docker data once a week, noted in target/, so repeated builds do not fill the disk.
prune() {
  mark="$state/last-prune"
  if [ ! -f "$mark" ] || [ -n "$(find "$mark" -mtime +7)" ]; then
    docker system prune --force --filter until=168h >/dev/null
    mkdir -p "$state"
    touch "$mark"
  fi
}

# The host port Docker picked for a service's port; fails when the service is not running.
port() {
  address=$(compose port "$1" "$2" 2>/dev/null || true)
  if [ -z "$address" ]; then
    echo "$1 is not running: run \`moon run local:up\` first" >&2
    exit 1
  fi
  echo "${address##*:}"
}

case "${1:-}" in
  up)
    notes_key
    service_keys
    build_tool
    prune
    compose up --build --detach --wait --wait-timeout 600
    # The operator's credential, printed by the install only at first start.
    compose logs --no-log-prefix conductor-install
    # The migrations, the install, OpenBao's preparation and the seed have done their work; their
    # stopped containers would only make the project look half up.
    compose rm --force conductor-migrate conductor-install vault-migrate openbao-init seed >/dev/null
    ;;
  ports)
    platform=$(port conductor 8080)
    notes=$(port notes 8080)
    postgres=$(port postgres 5432)
    printf 'platform=%s\nnotes=%s\npostgres=%s\n' "$platform" "$notes" "$postgres"
    ;;
  down)
    compose down --volumes --remove-orphans
    rm -rf "$secrets"
    ;;
  *)
    echo "usage: run.sh up|ports|down" >&2
    exit 2
    ;;
esac
